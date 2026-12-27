use crate::{data, disk::file, events, hidden, word, Result};
use game::{read, store, write, Game};
use machine::{disk, key_name, key_number, sha256, typed_key, Host, Input, Machine, Start, DISK, FRAME_MS, RAM, SOUND_RATE};
use serde::Deserialize;
use session::Place;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

const TICK: f64 = 65536.0 * 1000.0 / 1193182.0;
const SYNC: usize = SOUND_RATE * 2;
const GAP: usize = (FRAME_MS as usize + 1) * SOUND_RATE / 1000;
const LATE: u64 = 6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    counter: String,
    adds: Option<u32>,
    wraps: Option<u32>,
    dots: [usize; 2],
    keys: String,
    command: Option<String>,
    mode: Option<u8>,
}

fn scripts(game: &Game) -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("PORTKIT_JUDGE") {
        return Ok(p.into());
    }
    for path in [Some(game.folder.as_path()), std::env::current_exe().ok().as_deref(), std::env::current_dir().ok().as_deref()]
        .into_iter()
        .flatten()
    {
        for dir in path.ancestors() {
            for folder in [dir.join("judge"), dir.join("kit/judge")] {
                if folder.join("ordinary.py").is_file() {
                    return Ok(folder);
                }
            }
        }
    }
    Err("set PORTKIT_JUDGE to the judge directory".into())
}

fn text(path: &Path) -> Result<String> {
    String::from_utf8(read(path)?).map_err(|e| e.to_string())
}

fn scan(key: &str) -> Result<u16> {
    let own = key_number(key).and_then(key_name);
    match own {
        Some("leftctrl" | "rightctrl") => Some(0x1d),
        Some("leftshift") => Some(0x2a),
        Some("rightshift") => Some(0x36),
        Some("leftalt" | "rightalt") => Some(0x38),
        _ => typed_key(key).map(|word| word >> 8),
    }
    .ok_or_else(|| format!("no scan code for {key}"))
}

fn code(name: &str) -> Result<u16> {
    if name.is_empty() {
        return Ok(0xfffe);
    }
    match name.split_at_checked(1) {
        Some(("+", key)) if !key.is_empty() => Ok(0xff00 | scan(key)?),
        Some(("-", key)) if !key.is_empty() => Ok(0xff80 | scan(key)?),
        _ => word(name),
    }
}

fn keys(route: &Route, seconds: u64) -> Result<Vec<u8>> {
    let mut ticks = 0u64;
    let mut result = vec![];
    let finish = (seconds + 4) * 1000;
    let events = events(&route.keys)?;
    let size = (events.len() + 1) * 4;
    for (ms, name) in events.into_iter().take_while(|(ms, _)| *ms < finish).chain([(finish, "")]) {
        let at = (ticks + 1).max((ms as f64 / TICK).round() as u64);
        result.extend_from_slice(&((at - ticks) as u16).to_le_bytes());
        result.extend_from_slice(&code(name)?.to_le_bytes());
        ticks = at;
    }
    if ticks as f64 * TICK > (finish + 100) as f64 {
        return Err("too many keys for the BIOS timer".into());
    }
    result.resize(size, 0);
    Ok(result)
}

struct Guest {
    program: Vec<u8>,
    fields: HashMap<String, usize>,
}

impl Guest {
    fn logged(&self, ram: &[u8]) -> Result<usize> {
        let base = (0..0xa0000)
            .step_by(16)
            .find(|&at| ram[at..].starts_with(&[0xcd, 0x20]) && ram[at + 0x100..].starts_with(&self.program[..128]))
            .ok_or("the guest helper is not in memory")?;
        let at = base + self.fields["LOGPOS"];
        Ok((u16::from_le_bytes([ram[at], ram[at + 1]]) as usize - self.fields["LOG"]) / 4)
    }

    fn start(&self, image: &[u8]) -> Result<u16> {
        let f = &self.fields;
        let at = f["STACKB"] - f["LOG"] + f["START"] - f["OLD"];
        let bytes = file(image, "T1LOG.BIN")?;
        Ok(u16::from_le_bytes(bytes.get(at..at + 2).ok_or("short guest log")?.try_into().unwrap()))
    }
}

fn guest(folder: &Path, route: &Route, command: &str, keys: &[u8], seconds: u64) -> Result<Guest> {
    let base = folder.join(if route.counter == "polls" { "polls" } else { "counter" });
    let map = text(&base.with_extension("map"))?;
    let fields = map
        .lines()
        .map(|line| {
            let (k, v) = line.split_once(' ').ok_or("bad guest layout")?;
            Ok((k.to_string(), v.parse::<usize>().map_err(|e| e.to_string())?))
        })
        .collect::<Result<HashMap<_, _>>>()?;
    let hex = text(&base.with_extension("hex"))?;
    let mut program = hex
        .trim()
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).map_err(|e| e.to_string())?, 16).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>>>()?;
    let mut put = |key: &str, bytes: &[u8]| -> Result<()> {
        let at = fields.get(key).ok_or_else(|| format!("missing {key} in guest map"))?.checked_sub(0x100).ok_or("bad guest offset")?;
        program.get_mut(at..at + bytes.len()).ok_or("short guest")?.copy_from_slice(bytes);
        Ok(())
    };
    let (exe, tail) = command.trim().split_once(' ').unwrap_or((command.trim(), ""));
    let mut exe = exe.to_ascii_uppercase();
    if !exe.contains('.') {
        exe.push_str(".EXE")
    }
    if !exe.ends_with(".EXE") || !command.is_ascii() || exe.len() >= fields["KEYS"] - fields["NGAME"] || tail.len() > 125 {
        return Err("the judge needs an ASCII DOS executable command and a short argument list".into());
    }
    if keys.len() > fields["LOG"] - fields["KEYS"] {
        return Err("key route exceeds guest buffer".into());
    }
    put("NGAME", exe.as_bytes())?;
    let digits = |n: u64| (n / 10 * 16 + n % 10) as u8;
    put("UNTIL", &[digits((seconds + LATE) % 60), digits((seconds + LATE) / 60)])?;
    let args = if tail.is_empty() { String::new() } else { format!(" {tail}") };
    put("TAIL", &[vec![args.len() as u8], args.into_bytes(), vec![13]].concat())?;
    if route.counter != "polls" {
        let place: Place = route.counter.parse()?;
        if place.part != exe.trim_end_matches(".EXE") || place.at >= 0xa0000 {
            return Err("counter must be a word of the started program".into());
        }
        put("SEGMENT", &(0x10 + (place.at >> 4) as u16).to_le_bytes())?;
        put("OFFSET", &(place.at as u16 & 15).to_le_bytes())?;
    }
    Ok(Guest { program, fields })
}

#[derive(Default)]
struct Recording {
    start: u16,
    pictures: Vec<(usize, String)>,
    sound: Vec<u8>,
    passes: Vec<u16>,
}

fn pace(image: &[u8], guest: &Guest, readings: usize) -> Result<Vec<u16>> {
    if readings * 4 >= guest.fields["STACKB"] - guest.fields["LOG"] {
        return Err("the game's timer fills the pass log: choose fewer seconds".into());
    }
    let bytes = file(image, "T1LOG.BIN")?;
    let mut out = vec![];
    for (i, item) in bytes.chunks_exact(4).take(readings).enumerate() {
        let tick = (i + 1) * 2;
        if (tick as f64 * TICK * SOUND_RATE as f64 / 1000.) as usize >= SYNC {
            if u16::from_le_bytes([item[2], item[3]]) as usize != tick {
                return Err(format!("missing pass reading at guest tick {tick}"));
            }
            out.push(u16::from_le_bytes([item[0], item[1]]))
        }
    }
    Ok(out)
}

fn record(game: &Game, base: &str, image: &[u8], route: &Route, end: usize, folder: &Path, guest: &Guest) -> Result<(Recording, usize)> {
    let began = Instant::now();
    let core = store().join("core");
    let settings = format!("{base}[autoexec]\n@echo off\nimgmount c HardDiskDrive.img\nc:\nT1GO.COM\n");
    let mut machine = Machine::start(
        Host::at(&core.join("waterboxhost.dll"))?,
        &Start { core: &read(&core.join("dosbox.wbx"))?, disk: image, settings: &settings, joysticks: [false; 2] },
    )?;
    let [w, h] = route.dots;
    let mut last = Vec::new();
    let mut rec = Recording::default();
    let mut sync = None;
    let mut total = 0;
    let mut baseline = None;
    let input = Input::default();
    let limit = (2 * end / SOUND_RATE + 60) as u64 * 1000;
    let mut readings = None;
    while readings.is_none() || file(machine.memory(DISK), "T1MEM.BIN").is_err() {
        machine.advance(&input);
        let audio = machine.sound();
        for pair in audio.chunks_exact(2) {
            let sample = pair[0] as i32;
            let base = *baseline.get_or_insert(sample);
            if sync.is_none() && (sample - base).abs() > 200 {
                sync = Some(total)
            }
            if let Some(z) = sync {
                if (SYNC..end).contains(&(total - z)) {
                    rec.sound.extend_from_slice(&pair[0].to_le_bytes());
                    rec.sound.extend_from_slice(&pair[1].to_le_bytes());
                }
            }
            total += 1;
        }
        if machine.ms() > limit {
            return Err(format!("the guest helper has not ended after {limit} ms on the core"));
        }
        let Some(z) = sync else { continue };
        if readings.is_none() && total >= z + end {
            readings = Some(guest.logged(machine.memory(RAM))?)
        }
        let (width, height, picture) = machine.picture();
        if !(width == w || width == 2 * w)
            || !(height == h || height == 2 * h)
            || route.mode.is_some_and(|mode| machine.memory(RAM)[0x449] != mode)
        {
            continue;
        }
        if last == picture {
            continue;
        }
        last.clear();
        last.extend_from_slice(picture);
        let mut rgb = Vec::with_capacity(3 * w * h);
        for row in picture.chunks_exact(width).step_by(height / h) {
            for p in row.iter().step_by(width / w) {
                rgb.extend_from_slice(&[(*p >> 18) as u8 & 63, (*p >> 10) as u8 & 63, (*p >> 2) as u8 & 63])
            }
        }
        let print = sha256::hex(&rgb);
        if rec.pictures.last().is_none_or(|(_, p)| p != &print) {
            rec.pictures.push((total - z, print))
        }
    }
    let readings = readings.unwrap_or_default();
    rec.start = guest.start(machine.memory(DISK))?;
    rec.passes = pace(machine.memory(DISK), guest, readings)?;
    let shots = rec.pictures.iter().map(|(t, p)| format!("{t} {p}\n")).collect::<String>();
    write(&folder.join("core.pictures"), shots.as_bytes())?;
    write(&folder.join("core.pcm"), &rec.sound)?;
    println!("{} core {:.2}s wall sync={sync:?}", game.name, began.elapsed().as_secs_f64());
    Ok((rec, readings))
}

fn ordinary(folder: &Path, end: usize, guest: &Guest, readings: usize) -> Result<Recording> {
    let raw = read(&folder.join("ordinary.pcm"))?;
    let mut rec = Recording { sound: raw.get(SYNC * 4..end * 4).ok_or("short ordinary sound")?.to_vec(), ..Recording::default() };
    for line in text(&folder.join("ordinary.pictures"))?.lines() {
        let (t, p) = line.split_once(' ').ok_or("bad ordinary picture")?;
        rec.pictures.push((t.parse().map_err(|_| "bad picture time")?, p.into()));
    }
    let image = read(&folder.join("HardDiskDrive.img"))?;
    rec.start = guest.start(&image)?;
    rec.passes = pace(&image, guest, readings)?;
    Ok(rec)
}

fn passes(readings: &[u16], adds: u32, wraps: u32) -> Result<u64> {
    let mut sum = 0;
    for v in readings.windows(2) {
        let by = (v[1] as i64 - v[0] as i64).rem_euclid(wraps as i64) as u32;
        if v[1] as u32 > wraps || by % adds != 0 {
            return Err(format!("the counter went from {} to {}: it does not add {adds} and wrap at {wraps}", v[0], v[1]));
        }
        sum += (by / adds) as u64
    }
    Ok(sum)
}

#[derive(Debug, PartialEq, Copy, Clone)]
enum Difference {
    Start,
    Picture(usize),
    Sound(usize),
    Pass(usize),
}

fn mismatch<T: Eq>(a: &[T], b: &[T]) -> Option<usize> {
    if a == b {
        None
    } else {
        Some(a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len())))
    }
}

fn compare(a: &Recording, b: &Recording, end: usize) -> std::result::Result<(usize, usize), Difference> {
    if a.start != b.start {
        return Err(Difference::Start);
    }
    let mut max = 0;
    let mut count = 0;
    loop {
        let left = a.pictures.get(count);
        let right = b.pictures.get(count);
        if left.is_none_or(|x| x.0 >= end) && right.is_none_or(|x| x.0 >= end) {
            break;
        }
        let (Some((x, p)), Some((y, q))) = (left, right) else { return Err(Difference::Picture(count)) };
        max = max.max(x.abs_diff(*y));
        if p != q || max > GAP {
            return Err(Difference::Picture(count));
        }
        count += 1;
    }
    if let Some(i) = mismatch(&a.sound, &b.sound) {
        return Err(Difference::Sound(i / 2));
    }
    if let Some(i) = mismatch(&a.passes, &b.passes) {
        return Err(Difference::Pass(i));
    }
    Ok((count, max))
}

fn plant(r: &mut Recording, end: usize) -> Result<()> {
    let index = r.pictures.partition_point(|p| p.0 < end) / 2;
    if index == 0 || r.passes.is_empty() || r.sound.is_empty() {
        return Err("incomplete recording".into());
    }
    let mut bad = Recording { start: r.start, pictures: r.pictures.clone(), sound: r.sound.clone(), passes: r.passes.clone() };
    let check = |bad: &Recording, d: Difference| -> Result<()> {
        if compare(r, bad, end).err() != Some(d) {
            return Err("judge missed a planted difference".into());
        }
        println!("CAUGHT {d:?}");
        Ok(())
    };
    bad.start ^= 1;
    check(&bad, Difference::Start)?;
    bad.start ^= 1;
    let old = std::mem::take(&mut bad.pictures[index].1);
    check(&bad, Difference::Picture(index))?;
    bad.pictures[index].1 = old;
    let t = bad.pictures[index].0;
    bad.pictures[index].0 += GAP + 1;
    check(&bad, Difference::Picture(index))?;
    bad.pictures[index].0 = t;
    let i = bad.sound.len() / 2;
    bad.sound[i] ^= 1;
    check(&bad, Difference::Sound(i / 2))?;
    bad.sound[i] ^= 1;
    let j = bad.passes.len() / 2;
    bad.passes[j] = bad.passes[j].wrapping_add(1);
    check(&bad, Difference::Pass(j))?;
    Ok(())
}

pub fn run(game: &Game, seconds: u64, cycles: Option<u32>) -> Result<()> {
    if !(1..=780).contains(&seconds) {
        return Err("choose 1 to 780 seconds within the guest log".into());
    }
    let end = SYNC + seconds as usize * SOUND_RATE;
    let route: Route = data(&game.path("cards/judge.toml"))?;
    let [w, h] = route.dots;
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err("invalid picture dimensions".into());
    }
    let (adds, wraps) = (route.adds.unwrap_or(1), route.wraps.unwrap_or(65536));
    if adds == 0 || !(1..=65536).contains(&wraps) || wraps % adds != 0 {
        return Err("adds must divide wraps, and wraps is 65536 at most".into());
    }
    let how = game.starts.get("").ok_or("unknown start")?;
    let scripts = scripts(game)?;
    let keys = keys(&route, seconds)?;
    let guest = guest(&scripts, &route, route.command.as_ref().unwrap_or(&how.command), &keys, seconds)?;
    let image = disk::for_folder(
        &read(&store().join("core/blank.img"))?,
        &game.files,
        &[("T1GO.COM".into(), guest.program.clone()), ("T1KEYS.BIN".into(), keys)],
    )?;
    let folder = game.out.join(format!(
        "judge/{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis()
    ));
    let mut base = text(&store().join("core/settings.conf"))?;
    for own in [game.told.get("settings").and_then(|s| s.as_str()).unwrap_or_default(), &how.settings] {
        if !own.is_empty() {
            base.push_str(&format!("\n{own}\n"))
        }
    }
    if let Some(cycles) = cycles.or(how.cycles) {
        println!("fixed cycles={cycles}");
        base.push_str(&format!("[cpu]\ncycles=fixed {cycles}\n"))
    }
    write(&folder.join("base.conf"), base.as_bytes())?;
    write(&folder.join("HardDiskDrive.img"), &image)?;
    let exe = store().join("unchanged/dosbox-x.exe");
    println!("judge {} {seconds}s {} DOSBox-X={} disk={}", game.name, folder.display(), sha256::hex(&read(&exe)?), sha256::hex(&image));
    let child = hidden("python")
        .arg("-B")
        .arg(scripts.join("ordinary.py"))
        .arg(&folder)
        .arg(&exe)
        .arg(w.to_string())
        .arg(h.to_string())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let core = record(game, &base, &image, &route, end, &folder, &guest);
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    if !output.status.success() {
        return Err(format!("capture failed: {}", String::from_utf8_lossy(&output.stderr)));
    }
    let (mut a, readings) = core?;
    let mut b = ordinary(&folder, end, &guest, readings)?;
    if a.sound.len() != seconds as usize * SOUND_RATE * 4 {
        return Err("short core audio".into());
    }
    for (name, r) in [("core", &mut a), ("ordinary", &mut b)] {
        if r.pictures.is_empty() {
            return Err(format!("no {name} pictures"));
        }
        let first = r.pictures.partition_point(|v| v.0 < SYNC);
        r.pictures.drain(..first.saturating_sub(1));
        if let Some((t, _)) = r.pictures.first_mut().filter(|v| v.0 < SYNC) {
            *t = SYNC
        }
        let lines = r.passes.iter().map(|n| format!("{n}\n")).collect::<String>();
        write(&folder.join(format!("{name}.passes")), lines.as_bytes())?;
    }
    plant(&mut a, end)?;
    let (pictures, gap) = compare(&a, &b, end).map_err(|diff| match diff {
        Difference::Start => format!("the two sides did not start alike: timer at {} on the core, {} on ordinary DOSBox-X", a.start, b.start),
        Difference::Picture(i) => format!("picture {i} core={:?} ordinary={:?}", a.pictures.get(i), b.pictures.get(i)),
        d => format!("first difference {d:?}"),
    })?;
    let passes = passes(&a.passes, adds, wraps)?;
    if passes == 0 {
        return Err(match route.counter.as_str() {
            "polls" => "the game never asks DOS, the BIOS or the mouse for input: name a word of its own that counts its passes, and give its keys as +key and -key".into(),
            place => format!("{place} never advanced"),
        });
    }
    println!(
        "PASS {} {seconds}s start={} pictures={pictures} max_gap_ms={:.3} stereo_pairs={} counter={} readings={} passes={passes}",
        game.name,
        a.start,
        gap as f64 * 1000. / SOUND_RATE as f64,
        a.sound.len() / 4,
        route.counter,
        a.passes.len()
    );
    Ok(())
}
