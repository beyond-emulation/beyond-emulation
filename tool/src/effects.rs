use game::{read, write, Game, With};
use machine::sha256;
use session::{Ask, Moment, Picture, Place, Script, Session, Step};
use toml::{Table, Value};

type Result<T> = std::result::Result<T, String>;

pub fn applies(args: &[String]) -> bool {
    let [_, game, card, ..] = args else { return false };
    Game::open(game).and_then(|g| g.data(&format!("cards/{card}.toml")))
        .is_ok_and(|c| c.is_some_and(|t| t.contains_key("effect")))
}

fn text<'a>(table: &'a Table, name: &str) -> Result<&'a str> {
    table.get(name).and_then(Value::as_str).filter(|v| !v.is_empty()).ok_or(format!("missing {name}"))
}

fn time(table: &Table, name: &str) -> Result<u64> {
    table.get(name).and_then(Value::as_integer).and_then(|v| v.try_into().ok()).ok_or(format!("missing {name}"))
}

fn location(s: &mut Session, card: &Table, key: &str) -> Result<usize> {
    let p = text(card, key)?.parse()?;
    s.world().find(&p).ok_or(format!("{p} not loaded"))
}

struct Side {
    s: Session,
    model: bool,
    on: bool,
    fault: &'static str,
    saved: Option<Moment>,
    delay: u64,
    hits: usize,
    fired: bool,
    expected: Option<Picture>,
}

#[derive(PartialEq)]
struct Seen {
    step: Step,
    regs: session::Regs,
    clock: (u64, u64),
    memory: Vec<Vec<u8>>,
    raw: (usize, usize, Vec<u32>),
    sound: Vec<i16>,
    paint: String,
    requests: Vec<Ask>,
    paused: bool,
}

impl Seen {
    fn difference(&self, other: &Self) -> Option<String> {
        macro_rules! check {
            ($($f:ident),*) => { $(if self.$f != other.$f {return Some(stringify!($f).into())})* }
        }
        check!(step, requests, paused, clock, regs, memory, raw, sound, paint);
        None
    }
}

impl Side {
    fn new(g: &Game, m: &Moment, card: &Table, model: bool, on: bool, fault: &'static str) -> Result<Self> {
        let mut s = g.load_with(m, &With { bare: model, ..With::default() })?;
        for (name, _) in s.switches() { s.switch(&name, false)?; }
        if text(card, "effect")? == "number" {
            s.probe(&[text(card, "before")?.parse()?, text(card, "after")?.parse()?])?;
        }
        let expected = if text(card, "effect")? == "picture" { Some(layer::read_art(g, text(card, "image")?)?) } else { None };
        Ok(Self { s, model, on, fault, saved: None, delay: 0, hits: 0, fired: false, expected })
    }

    fn tick(&mut self, g: &Game, card: &Table, case: &Table, ms: u64, end: u64) -> Result<Vec<Seen>> {
        let effect = text(card, "effect")?;
        let positive = !case.contains_key("lookalike");
        let switch = text(card, "change")?;
        let s = &mut self.s;
        if !self.model && (ms == 10 || ms == end + 10) { s.switch(switch, self.on && ms == 10)?; }
        let start = if self.fault == "early" { 0 } else { 10 };
        let armed = self.on && (start..=end).contains(&ms);
        let active = self.model && armed && positive;
        let duplicate = self.fault == "twice" && ms == 30;
        let wrong = self.fault == "one";
        let near = self.fault == "neighbour";
        let mut requests = Vec::new();
        let mut hold = false;
        if effect == "number" || effect == "keys" {
            let keys;
            let original = if let Ok(control) = text(case, "pad") {
                keys = window::pad_keys(g, control)?.join(" ");
                if keys.is_empty() { return Err(format!("unbound pad {control}")); }
                &keys
            } else { text(case, "key")? };
            let key = if active && effect == "keys" { text(case, "to")? } else { original };
            if ms == start || ms == end || duplicate {
                let key = if active && (wrong || near) { if near { original } else { text(card, "wrong")? } } else { key };
                for k in key.split_whitespace() {
                    if session::key_number(k).is_none() { return Err(format!("unknown key {k}")); }
                    s.key(k, ms != end && !duplicate, false);
                }
            }
        } else if effect == "pause" || effect == "slots" {
            if ms == start || ms == end || duplicate {
                let k = if ms == end { "second" } else { "key" };
                if active && effect == "slots" {
                    let slot = text(card, "slot")?.to_string();
                    requests.push(if ms == end || near { Ask::Load(slot) } else if wrong { Ask::Save(slot + "-other") } else { Ask::Save(slot) });
                } else if !active {
                    let key = text(case, k)?;
                    s.key(key, true, false);
                    s.key(key, false, false);
                }
            }
            hold = active && effect == "pause" && ms < end && !(wrong && ms == start || duplicate);
        }
        if !self.model { requests = s.asked(); }
        if effect == "slots" && positive && self.on {
            let slot = text(card, "slot")?.to_string();
            if ms == 10 && requests == [Ask::Save(slot.clone())] {
                let moment = s.save()?;
                if self.model { self.saved = Some(moment); } else { g.keep("twin-slot", &moment)?; }
            }
            if ms == end && requests == [Ask::Load(slot)] {
                if self.model { s.load(self.saved.as_ref().ok_or("no reference save")?)?; }
                else { s.machine.park()?; *s = g.load(&g.moment("twin-slot")?)?; }
                s.blur();
            }
        }
        if ms == end / 2 {
            let m = Moment::from_bytes(&s.save()?.to_bytes())?;
            s.load(&m)?;
        }
        if hold { self.delay += 10; }
        let mut frames = Vec::new();
        loop {
            let step = if hold { Step::Frame } else { s.next()? };
            let complete = step == Step::Frame;
            let projected = self.model && armed && effect == "number";
            let mut patch = None;
            if effect == "number" {
                let old = time(card, "old")? as u16;
                let new = time(card, "new")? as u16;
                let field = location(s, card, "value")?;
                if let Step::Before(p) = &step {
                    if p == &text(card, "after")?.parse::<Place>()? {
                        self.hits += 1;
                        if projected && positive {
                            if s.world().word(field) != old { return Err("unmodified instruction did not write the old value".into()); }
                            s.world().set_word(field + usize::from(near), new + u16::from(wrong));
                            if self.fault == "twice" { s.world().set_word(field, new + new - old); }
                        }
                    }
                }
                if projected {
                    let code = location(s, card, "operand")?;
                    if s.world().word(code) != old { return Err("instruction signature mismatch".into()); }
                    s.world().set_word(code, new);
                    patch = Some((code, old));
                }
            }
            let memory = s.machine.areas().iter().map(|(k, _)| s.machine.memory(k).to_vec()).collect();
            if let Some((code, old)) = patch { s.world().set_word(code, old); }
            let mut picture = Picture::default();
            s.picture((1, 1), &mut picture);
            if active && effect == "picture" {
                picture = self.expected.as_ref().unwrap().clone();
                if wrong { picture.pixels[0] ^= 1; }
                if near { picture.pixels.rotate_right(1); }
                if duplicate { s.picture((1, 1), &mut picture); }
            }
            let rgb = picture.pixels.iter().flat_map(|p| p.to_be_bytes().into_iter().skip(1)).collect::<Vec<_>>();
            let mut paint = sha256::hex(&rgb);
            let paused = hold || s.stands();
            if paused && effect == "pause" {
                let visible = picture.pixels.first().is_some_and(|p| *p & 0xffffff == time(card, "heading").unwrap_or_default() as u32)
                    && picture.pixels.iter().take(picture.width * 16).any(|p| *p & 0xffffff == time(card, "ink").unwrap_or_default() as u32);
                if hold && !near || visible { paint = "visible pause".into(); }
            }
            let (w, h, pixels) = s.machine.picture();
            let sound = if hold { vec![0; s.sound().len()] } else { s.sound().to_vec() };
            if self.on && positive && (ms == start && !duplicate || duplicate) {
                self.fired |= match self.fault {
                    "twice" => duplicate,
                    "one" | "neighbour" if effect == "number" => self.hits != 0,
                    _ => true,
                };
            }
            if self.on && positive && effect == "number" && self.hits > 0 { self.fired = true; }
            frames.push(Seen { step, regs: s.registers(), clock: (s.now(), s.clock() + self.delay), memory,
                raw: (w, h, pixels.to_vec()), sound, paint, requests: requests.clone(), paused });
            if complete { break; }
        }
        Ok(frames)
    }
}

fn compare(g: &Game, m: &Moment, c: &Table, case: &Table, on: bool, fault: &'static str) -> Result<()> {
    let title = text(case, "name")?;
    let mut a = Side::new(g, m, c, true, on, "")?;
    a.s.machine.park()?;
    let wrong_on = match fault { "unchanged" => false, "dead" => true, _ => on };
    let mut b = Side::new(g, m, c, !fault.is_empty(), wrong_on, fault)?;
    let end = time(case, "end")?;
    if end < 60 || end % 20 != 0 { return Err("end must be a multiple of 20 ms, at least 60".into()); }
    for ms in (0..=end + 40).step_by(10) {
        b.s.machine.park()?;
        a.s.machine.wake()?;
        let expected = a.tick(g, c, case, ms, end)?;
        a.s.machine.park()?;
        b.s.machine.wake()?;
        let actual = b.tick(g, c, case, ms, end)?;
        let diff = expected.iter().zip(&actual).find_map(|(x, y)| x.difference(y))
            .or_else(|| (expected.len() != actual.len()).then(|| "stops".to_string()));
        if let Some(diff) = diff {
            let detail = format!("{title} {ms} ms, {diff}");
            if fault.is_empty() || !(b.fired || fault == "unchanged") {
                return Err(format!("unexpected difference on={on} {fault} {detail}"));
            }
            println!("CAUGHT {fault} {detail}");
            return Ok(());
        }
    }
    if !fault.is_empty() { return Err(format!("missed {fault}")); }
    if text(c, "effect")? == "number" && a.hits != usize::from(!case.contains_key("lookalike")) {
        return Err(format!("wrong instruction count {}", a.hits));
    }
    println!("PASS {title} on={on} frames={} restored={} ms", end/10+5, end/2);
    Ok(())
}

pub fn run(args: &[String]) -> Result<bool> {
    let [_, game, name, flags @ ..] = args else { return Err("expected game and card".into()) };
    let faults = flags == ["--faults"];
    if (!flags.is_empty() && !faults) || name.contains(['/', '\\', ':']) { return Err("expected a card and optional --faults".into()); }
    let g = Game::open(game)?;
    let file = format!("cards/{name}.toml");
    let c = g.data(&file)?.ok_or("missing card")?;
    let route = text(&c, "route")?;
    let cases = c.get("case").and_then(Value::as_array).ok_or("no cases")?.iter()
        .map(|v| v.as_table().ok_or("bad case")).collect::<std::result::Result<Vec<_>, _>>()?;
    let n = cases.iter().filter(|v| !v.contains_key("lookalike")).count();
    if n < 2 || n == cases.len() || cases[0].contains_key("lookalike") { return Err("two positives first and a look-alike required".into()); }
    if !matches!(text(&c, "effect")?, "number" | "pause" | "slots" | "keys" | "picture") { return Err("unknown effect".into()); }
    let mut source = include_str!("effects.rs").replace("\r\n", "\n");
    if let Ok(file) = text(&c, "image") { source.push_str(&sha256::hex(&read(&g.path("art").join(file))?)); }
    for path in [file.as_str(), "game.toml", "window.toml", route] {
        source.push_str(&sha256::hex(String::from_utf8_lossy(&read(&g.path(path))?).replace("\r\n", "\n").as_bytes()));
    }
    let pin = sha256::hex(source.as_bytes());
    let path = g.out.join(format!("twin/{name}.sha256"));
    let checked = g.path(&format!("cards/{name}.sha256"));
    let mut frozen = false;
    for p in [&path, &checked].into_iter().filter(|p| p.is_file()) {
        if String::from_utf8_lossy(&read(p)?).trim() != pin { return Err(format!("changed card or judge {}", p.display())); }
        frozen = true;
    }
    println!("{} {pin}", text(&c, "wish")?);
    for (i, case) in cases.iter().enumerate() {
        let m = {
            let mut s = g.start_with(&With { bare: true, ..With::default() })?;
            let mut script = Script::new(&String::from_utf8_lossy(&read(&g.path(route))?))?;
            s.play(&mut script, None, Some(time(case, "from")?))?;
            if let Ok(keys) = text(case, "setup") { s.play(&mut Script::new(&keys.replace(';', "\n"))?, None, None)?; }
            if case.get("audible").and_then(Value::as_bool) == Some(true) && s.sound().iter().all(|v| *v == 0) {
                return Err("expected sound before pause".into());
            }
            s.save()?
        };
        if i == 0 && (faults || !frozen) {
            for fault in ["unchanged", "early", "twice", "neighbour", "one", "dead"] {
                compare(&g, &m, &c, case, fault != "dead", fault)?;
            }
            write(&path, format!("{pin}\n").as_bytes())?;
            if faults { return Ok(true); }
        }
        for on in [false, true] { compare(&g, &m, &c, case, on, "")?; }
    }
    Ok(true)
}
