use crate::{card::*, compare::View, disk, events, hidden, rule, Result};
use game::{Game, With};
use machine::{sha256, DISK, RAM};
use session::{Moment, Place, Session, Step, FRAME_MS, REG_NAMES};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

enum Wire {
    Sender(std::io::BufWriter<std::io::Stdout>),
    Reader(std::io::BufReader<std::process::ChildStdout>),
}
impl Wire {
    fn sender(&self) -> bool {
        matches!(self, Self::Sender(_))
    }
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        let Self::Sender(w) = self else { return Err("expected sender".into()) };
        w.write_all(&(packet.len() as u64).to_le_bytes()).and_then(|_| w.write_all(packet)).map_err(|e| e.to_string())
    }
    fn receive(&mut self) -> Result<Vec<u8>> {
        let Self::Reader(r) = self else { return Err("expected reader".into()) };
        let mut header = [0; 8];
        r.read_exact(&mut header).map_err(|e| format!("reference stopped: {e}"))?;
        let len = u64::from_le_bytes(header);
        if len > 1 << 30 {
            return Err("invalid reference packet".into());
        }
        let mut bytes = vec![0; len as usize];
        r.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}

pub fn reference(game: &Game, name: &str, n: usize, arm: &str, pin: &str) -> Result<()> {
    let (card, current) = Card::open(game, name)?;
    if pin != current {
        return Err("reference judge changed".into());
    }
    let case = card.case.get(n).ok_or("no such case")?;
    let arm = [Arm::Off, Arm::On, Arm::Early, Arm::Twice, Arm::Neighbour, Arm::One, Arm::Dead, Arm::Unchanged]
        .into_iter()
        .find(|a| format!("{a:?}") == arm)
        .ok_or("unknown arm")?;
    let mut bytes = vec![];
    std::io::stdin().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut wire = Wire::Sender(std::io::BufWriter::with_capacity(262144, std::io::stdout()));
    Trial { game, card: &card, case, arm }.side(&Moment::from_bytes(&bytes)?, &mut wire)?;
    wire.send(b"complete")?;
    if let Wire::Sender(mut w) = wire {
        w.flush().map_err(|e| e.to_string())?
    }
    Ok(())
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Arm {
    Off,
    On,
    Unchanged,
    Early,
    Twice,
    Neighbour,
    One,
    Dead,
}

impl Arm {
    fn fault(self) -> bool {
        !matches!(self, Arm::Off | Arm::On)
    }
    fn positive(self) -> bool {
        !matches!(self, Arm::Off | Arm::Dead)
    }
}

struct Trial<'a> {
    game: &'a Game,
    card: &'a Card,
    case: &'a Case,
    arm: Arm,
}

#[derive(Default)]
struct Record {
    frames: usize,
    pairs: usize,
    hits: Vec<Place>,
    fired: bool,
    payment: Option<u64>,
    arrived: Option<u64>,
    saved: Option<u64>,
    text: String,
    reads: usize,
    first: Option<String>,
}

fn show(s: &Session, d: &Display, out: &mut Record, field: &Field, p: &Place) -> Result<()> {
    let r = s.registers();
    let reg = |name: &str| {
        REG_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(|i| r[i] as usize & 0xffff)
            .ok_or_else(|| format!("bad register {name}"))
    };
    let seg = reg(&d.segment)? * 16;
    let base = reg(&d.base)?;
    if p == &d.glyph.parse()? {
        let addr = seg + ((base + reg(&d.index)?) & 0xffff);
        out.text.push(*s.machine.memory(RAM).get(addr).ok_or("glyph outside RAM")? as char);
    } else if p == &d.read.parse()? && seg + base == at(s, &field.at)? && out.text.ends_with(&d.label) {
        out.reads += 1
    }
    Ok(())
}

fn restore(s: &mut Session) -> Result<()> {
    let m = s.save()?;
    s.load(&m)?;
    if m.session != s.save()?.session {
        return Err("session or change state lost on reload".into());
    }
    Ok(())
}

impl Trial<'_> {
    fn setup(&self, m: Option<&Moment>, disk: Option<Vec<u8>>, reference: bool) -> Result<Session> {
        let c = self.card;
        let version = reference && self.arm == Arm::On && !self.case.lookalike && c.version.is_some();
        let product = !reference && !self.arm.fault();
        let with = With { how: &c.start, bare: !version && (!product || c.rule.is_some()), disk, ..With::default() };
        let mut s = if let Some(m) = m { self.game.load_with(m, &with)? } else { self.game.start_with(&with)? };
        if product {
            if let Some(file) = &c.rule {
                s.add(rule::read_rule(self.game, file)?, false)?
            }
        }
        for (name, on) in s.switches() {
            if on {
                s.switch(&name, false)?
            }
        }
        if product {
            s.switch(&c.change, true)?;
            if self.arm == Arm::Off {
                s.switch(&c.change, false)?
            }
        }
        if version {
            s.switch(c.version.as_ref().unwrap(), true)?
        }
        if m.is_none() {
            c.boot(&mut s)?
        }
        s.probe(&c.probes()?)?;
        Ok(s)
    }

    fn observe(&self, s: &mut Session, step: &Step, ms: u64, out: &mut Record, cold: bool, reference: bool) -> Result<()> {
        let Some(c) = &self.card.credit else { return Ok(()) };
        if let Step::After(place) = step {
            if cold {
                if let Some(d) = self.card.reload.as_ref().and_then(|r| r.display.as_ref()) {
                    show(s, d, out, &c.value, place)?
                }
                if self.card.probes()?.contains(place) {
                    return Err(format!("unexpected rule probe on reload: {place}"));
                }
                return Ok(());
            }
            out.hits.push(place.clone());
            if *place == c.at.parse()? {
                if self.case.lookalike || out.payment.replace(ms).is_some() {
                    return Err(format!("unexpected or repeated credit at {place}"));
                }
                if !reference {
                    return Ok(());
                }
                let (_, paid, target) = self.case.amounts()?;
                let before = c.value.get(s)?;
                if before != paid {
                    return Err(format!("original at {place}: expected {paid}, saw {before}"));
                }
                if self.arm.positive() {
                    c.value.set(s, target)?;
                    if c.value.get(s)?.checked_sub(before) != Some(c.extra) {
                        return Err("independent credit failed".into());
                    }
                }
            }
        }
        if step == &Step::Frame && !cold && !self.arm.fault() {
            if out.arrived.is_none() && matches(s, &self.case.arrival)? {
                out.arrived = Some(ms)
            }
            if self.case.save_key.is_some_and(|key| ms > key) && out.saved.is_none() && matches(s, &self.case.saved)? {
                out.saved = Some(ms)
            }
        }
        Ok(())
    }

    fn plant(&self, s: &mut Session, step: &Step, ms: u64, out: &mut Record) -> Result<()> {
        if !self.arm.fault() || self.arm == Arm::Unchanged {
            return Ok(());
        }
        let Some(c) = &self.card.credit else {
            if step != &Step::Frame {
                return Ok(());
            }
            let effect = self.case.expect.first().ok_or("no fault target")?;
            let want = effect.equals;
            let early = self.card.faults.early.parse::<u64>().map_err(|_| "early needs ms")?;
            let twice = self.card.faults.repeat.parse::<u64>().map_err(|_| "repeat needs ms")?;
            if self.arm == Arm::Early && ms != early
                || self.arm != Arm::Early && ms != effect.ms && !(self.arm == Arm::Twice && ms == twice)
            {
                return Ok(());
            }
            let faulty = self.arm != Arm::Twice || ms == twice;
            let value = match self.arm {
                Arm::One => want ^ 1,
                Arm::Twice if faulty => want.wrapping_add(1),
                _ => want,
            };
            if let Some(field) = &effect.value {
                let mut loc: Place = field.at.parse()?;
                if self.arm == Arm::Neighbour {
                    loc = loc.after(1)
                }
                Field { at: loc.to_string(), bytes: field.bytes }.set(s, value)?;
            } else if let Some([x, y]) = effect.pixel {
                out.fired = faulty;
                s.add(Box::new(PaintFault(x + i32::from(self.arm == Arm::Neighbour), y, value, faulty)), true)?;
            } else {
                return Err("no positive target".into());
            }
            out.fired = faulty;
            return Ok(());
        };
        let Step::After(place) = step else { return Ok(()) };
        let at = place == &c.at.parse()?;
        let early = place == &self.card.faults.early.parse()?;
        let repeat = place == &self.card.faults.repeat.parse()?;
        let inject = match self.arm {
            Arm::Early => early,
            Arm::Twice => at || repeat,
            _ => at,
        };
        if inject {
            let mut loc: Place = c.value.at.parse()?;
            if self.arm == Arm::Neighbour {
                loc = loc.after(1)
            }
            let field = Field { at: loc.to_string(), bytes: c.value.bytes };
            let value = field.get(s)?.wrapping_add(c.extra).wrapping_add(u32::from(self.arm == Arm::One));
            let start = crate::card::at(s, &field.at)?;
            s.machine.ram()[start..start + field.bytes].copy_from_slice(&value.to_le_bytes()[..field.bytes]);
            out.fired = self.arm != Arm::Twice || repeat;
        }
        Ok(())
    }

    fn walk(&self, s: &mut Session, wire: &mut Wire, cold: bool) -> Result<Record> {
        let (c, k) = (self.card, self.case);
        let (from, until, keys) = if cold {
            let r = c.reload.as_ref().ok_or("no reload")?;
            (0, r.ms, &r.keys)
        } else {
            let (a, b) = if self.arm.fault() { (c.faults.from, c.faults.until) } else { (k.from, k.until) };
            (a, b, k.keys.as_ref().unwrap_or(&c.keys))
        };
        let active = !cold && self.arm.positive() && !k.lookalike;
        let allowed = if active { c.allow.as_slice() } else { &[] };
        let expected = if active { k.expect.as_slice() } else { &[] };
        let mut out = Record::default();
        let mut view = View::default();
        let events = events(keys)?;
        if events.iter().any(|(ms, _)| ms % FRAME_MS != 0) {
            return Err("use key times at frame boundaries".into());
        }
        let mut keys = events.into_iter().filter(|(ms, _)| *ms >= from).peekable();
        let mut clock = from;
        let mut checks = 0;
        let reference = wire.sender();
        let display = c.reload.as_ref().and_then(|r| r.display.as_ref()).filter(|_| cold);
        let mut tracing = false;
        let mut stops = 0;
        let mut last = std::time::Instant::now();
        let progress = |clock, ms, stops| {
            eprintln!(
                "{} {:?} {} {} route_ms={clock}/{until} machine_ms={ms} stops={stops}",
                k.name,
                self.arm,
                if reference { "reference" } else { "candidate" },
                if cold { "reload" } else { "play" }
            )
        };
        while clock < until {
            if !s.mid_frame() {
                if !cold && !self.arm.fault() && clock == k.resume {
                    restore(s)?
                }
                while let Some((_, key)) = keys.next_if(|(t, _)| *t == clock) {
                    send(s, key)?
                }
                if let Some(d) = display {
                    let observe = (d.from..d.until).contains(&clock);
                    if observe != tracing {
                        let mut probes = c.probes()?;
                        if observe {
                            probes.extend([d.glyph.parse::<Place>()?, d.read.parse()?])
                        }
                        s.probe(&probes)?;
                        tracing = observe;
                    }
                }
            }
            let step = s.next()?;
            let frame = step == Step::Frame;
            let ms = clock + if frame { FRAME_MS } else { 0 };
            if let Step::Before(_) = &step {
                stops += 1
            }
            if reference || !self.arm.fault() {
                self.observe(s, &step, ms, &mut out, cold, reference)?
            }
            if reference {
                let value = c.credit.as_ref().map(|r| r.value.get(s)).transpose()?;
                wire.send(&view.encode(s, &step, value))?;
            } else {
                self.plant(s, &step, ms, &mut out)?;
                let before = view.decode(s, &wire.receive()?)?;
                if frame {
                    checks += expected.iter().filter(|test| test.ms == ms).count()
                }
                if let Some(diff) = view.compare(s, &step, ms, allowed, expected)? {
                    let after = c.credit.as_ref().map(|r| r.value.get(s)).transpose()?;
                    let detail =
                        if let (Some(a), Some(b)) = (before, after) { format!("expected={a} observed={b}") } else { String::new() };
                    let point = match &step {
                        Step::Frame => "frame".into(),
                        Step::Before(p) => format!("before {p}"),
                        Step::After(p) => format!("after {p}"),
                    };
                    let why = format!("{ms}ms {point} {detail} {diff}");
                    if !self.arm.fault() || (!out.fired && self.arm != Arm::Unchanged) {
                        return Err(why);
                    }
                    out.first.get_or_insert(why);
                }
            }
            if frame {
                out.frames += 1;
                out.pairs += s.sound().len() / 2;
                clock = ms;
            }
            if last.elapsed().as_secs() >= 10 {
                progress(clock, s.now(), stops);
                last = std::time::Instant::now();
            }
        }
        if !self.arm.fault() {
            progress(clock, s.now(), stops)
        }
        if !reference && !self.arm.fault() && active && checks != k.expect.len() {
            return Err("some expectations never ran".into());
        }
        Ok(out)
    }

    fn balance(&self, s: &mut Session, cold: bool) -> Result<(u32, Vec<u8>)> {
        let value = if let Some(c) = &self.card.credit {
            let found = c.value.get(s)?;
            if !self.arm.fault() {
                let (_, paid, expected) = self.case.amounts()?;
                let wanted = if self.arm.positive() { expected } else { paid };
                if found != wanted {
                    return Err(format!("expected {wanted}, saw {found}"));
                }
                if cold && !self.case.arrival.is_empty() && !matches(s, &self.case.arrival)? {
                    return Err("arrival lost on reload".into());
                }
            }
            Some(found)
        } else {
            None
        };
        let mut disk = vec![];
        if !self.arm.fault() && !cold {
            disk = s.machine.memory(DISK).to_vec();
            if let Some(save) = &self.card.save {
                let file = disk::file(&disk, &save.file)?;
                if file.len() != save.bytes {
                    return Err(format!("{} has {} bytes", save.file, file.len()));
                }
                if let Some(v) = value {
                    let actual = number(&file, save.offset, self.card.credit.as_ref().unwrap().value.bytes)?;
                    if actual != v {
                        return Err(format!("disk holds {actual}, expected {v}"));
                    }
                }
            }
        }
        Ok((value.unwrap_or_default(), disk))
    }

    fn pair(&self, m: &Moment, name: &str, index: usize, pin: &str) -> Result<()> {
        use std::process::Stdio;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut child = hidden(exe)
            .arg("twin")
            .arg(&self.game.folder)
            .args([name, "--reference", &index.to_string(), &format!("{:?}", self.arm), pin])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| e.to_string())?;
        let result = (|| {
            child.stdin.take().ok_or("missing reference input")?.write_all(&m.to_bytes()).map_err(|e| e.to_string())?;
            let mut wire = Wire::Reader(std::io::BufReader::with_capacity(262144, child.stdout.take().ok_or("missing reference output")?));
            let message = self.side(m, &mut wire)?;
            if wire.receive()? != b"complete" {
                return Err("extra reference observation".to_string());
            }
            Ok(message)
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let message = result?;
        if !status.success() {
            return Err(format!("reference ended with {status}"));
        }
        println!("{message}");
        Ok(())
    }

    fn side(&self, m: &Moment, wire: &mut Wire) -> Result<String> {
        let (c, k, arm) = (self.card, self.case, self.arm);
        let reference = wire.sender();
        let mut s = self.setup(Some(m), None, reference)?;
        let log = self.walk(&mut s, wire, false)?;
        if arm.fault() {
            if reference {
                if c.credit.is_some() && log.payment.is_none() {
                    return Err("fault run missed credit".into());
                }
                return Ok(String::new());
            }
            let first = log.first.ok_or_else(|| format!("card missed {arm:?}"))?;
            let end = self.balance(&mut s, false)?.0;
            return Ok(format!("CAUGHT {arm:?} {first} eventual={end}"));
        }
        if c.credit.is_some() {
            let hits = k.hits.iter().map(|h| h.parse::<Place>()).collect::<Result<Vec<_>>>()?;
            if log.hits != hits || log.payment.is_some() == k.lookalike {
                return Err(format!("unexpected stops {:?}", log.hits));
            }
            if !k.arrival.is_empty() && log.arrived.is_none() {
                return Err("arrival not seen".into());
            }
            if let Some(key) = k.save_key {
                if !matches!((log.payment,log.arrived,log.saved),(Some(p),Some(a),Some(s)) if p<a&&a<key&&key<s) {
                    return Err(format!(
                        "payment, arrival and save out of order: {:?} {:?} {key} {:?}",
                        log.payment, log.arrived, log.saved
                    ));
                }
            }
        }
        let (value, disk) = self.balance(&mut s, false)?;
        drop(s);
        if reference {
            wire.send(&disk)?
        } else if disk != wire.receive()? {
            return Err("different disks".into());
        }
        let mut frames = log.frames;
        let mut samples = log.pairs;
        let mut reload = String::new();
        if let Some(r) = c.reload.as_ref().filter(|_| !k.lookalike) {
            let mut s = self.setup(None, Some(disk), reference)?;
            self.balance(&mut s, true)?;
            let end = self.walk(&mut s, wire, true)?;
            self.balance(&mut s, true)?;
            frames += end.frames;
            samples += end.pairs;
            reload = format!("cold={}ms", r.ms);
            if let Some(display) = &r.display {
                let label = format!("{}{value}", display.label);
                if end.reads == 0 || !end.text.contains(&label) {
                    return Err(format!("no matching read and display of {label}"));
                }
                reload.push_str(&format!(" display={label}"));
            }
        }
        Ok(format!("PASS {} {arm:?} value={value} payment_ms={:?} arrival_ms={:?} saved_ms={:?} {reload} frames={frames} stereo_pairs={samples} differences=0",k.name,log.payment,log.arrived,log.saved))
    }
}

struct PaintFault(i32, i32, u32, bool);
impl session::Change for PaintFault {
    fn name(&self) -> &str {
        if !self.3 {
            "plant"
        } else {
            "planted pixel"
        }
    }
    fn keep(&self, _: &mut session::Put) {}
    fn restore(&mut self, _: &mut session::Take) -> Result<()> {
        Ok(())
    }
    fn paint(&self, _: &session::World, canvas: &mut session::Canvas) {
        let x = (self.0 + canvas.layout.left as i32) as usize;
        let y = (self.1 + canvas.layout.top as i32) as usize;
        if x < canvas.width && y < canvas.height {
            canvas.pixels[y * canvas.width + x] = self.2
        }
    }
}

fn pinned(path: &Path, pin: &str, updating: bool) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    let old = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut history = old.split_whitespace();
    let first = history.next().ok_or("empty freeze record")?;
    let accepted = history.last().unwrap_or(first);
    if accepted != pin && updating {
        println!("EDITED {} first={first} previous={accepted} testing={pin}", path.display());
        return Ok(false);
    }
    if accepted != pin {
        return Err(format!("EDITED {} first={first} frozen={accepted} now={pin}", path.display()));
    }
    if first != pin {
        println!("EDITED {} first={first} tested={pin}", path.display());
    }
    Ok(true)
}

pub fn run(game: &Game, name: &str, faults: bool, worker: Option<(usize, &str)>) -> Result<()> {
    let (card, pin) = Card::open(game, name)?;
    let path = game.out.join(format!("twin/{name}.sha256"));
    let checked = game.path(&format!("cards/{name}.sha256"));
    let frozen = pinned(&path, &pin, false)? | pinned(&checked, &pin, faults)?;
    if let Some((n, expected)) = worker {
        if expected != pin || !frozen {
            return Err("judge changed while running".into());
        }
        let case = card.case.get(n).ok_or("unknown case")?;
        let m = card.moment(game, case, case.from)?;
        println!("{} moment={}", case.name, sha256::hex(&m.to_bytes()));
        for arm in [Arm::Off, Arm::On] {
            Trial { game, card: &card, case, arm }.pair(&m, name, n, &pin).map_err(|e| format!("{} {arm:?}: {e}", case.name))?;
        }
        return Ok(());
    }
    println!("{} {} {pin} {}", name, if frozen { "FROZEN" } else { "FIRST" }, card.wish);
    if faults || !frozen {
        let case = &card.case[0];
        let m = card.moment(game, case, card.faults.from)?;
        for arm in [Arm::Unchanged, Arm::Early, Arm::Twice, Arm::Neighbour, Arm::One, Arm::Dead] {
            Trial { game, card: &card, case, arm }.pair(&m, name, 0, &pin).map_err(|e| format!("{arm:?}: {e}"))?;
        }
        if !frozen {
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
            writeln!(file, "{pin}").map_err(|e| e.to_string())?;
            println!("FROZEN {}", path.display());
        }
    }
    if faults {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut passed = true;
    for batch in (0..card.case.len()).collect::<Vec<_>>().chunks(4) {
        let mut jobs = vec![];
        for n in batch {
            jobs.push(
                hidden(&exe)
                    .arg("twin")
                    .arg(&game.folder)
                    .args([name, "--case", &n.to_string(), &pin])
                    .stdout(std::process::Stdio::inherit())
                    .stderr(std::process::Stdio::inherit())
                    .spawn()
                    .map_err(|e| e.to_string())?,
            );
        }
        for mut job in jobs {
            passed &= job.wait().map_err(|e| e.to_string())?.success()
        }
    }
    if !passed {
        return Err(format!("one or more examples failed {pin}"));
    }
    println!("PASS {name} {} examples off and on {pin}", card.case.len());
    Ok(())
}
