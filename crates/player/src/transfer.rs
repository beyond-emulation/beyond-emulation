use crate::{observe::Reader, Result};
use machine::DISK;
use serde::Deserialize;
use session::{typed_key, Halt, Script, Session, FRAME_MS};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clock {
    ticks_per_second: u64,
    mouse: Option<[i32; 2]>,
    #[serde(default)]
    words: BTreeMap<String, u16>,
}

fn number(s: &str) -> Result<u64> {
    s.parse().map_err(|_| format!("bad time {s}"))
}

impl Clock {
    pub(crate) fn delay(&self, ticks: u64) -> Result<u64> {
        let per_frame = self.ticks_per_second as u128 * FRAME_MS as u128;
        if per_frame == 0 {
            return Err("zero tick rate".into());
        }
        let frames = (ticks as u128 * 1000 + per_frame / 2) / per_frame;
        u64::try_from(frames * FRAME_MS as u128).map_err(|_| "time too long".into())
    }

    pub(crate) fn word(&self, name: &str) -> Result<u16> {
        self.words
            .get(name)
            .copied()
            .or_else(|| name.strip_prefix("0x").and_then(|n| u16::from_str_radix(n, 16).ok()))
            .or_else(|| typed_key(name))
            .ok_or_else(|| format!("unknown key {name}"))
    }

    pub(crate) fn point(&self, s: &mut Session, x: &str, y: &str, buttons: &str, last: &mut u8) -> Result<()> {
        let [w, h] = self.mouse.ok_or("missing archive mouse dimensions")?;
        if w <= 0 || h <= 0 {
            return Err("invalid mouse dimensions".into());
        }
        let (width, height) = s.layout().game;
        let scale = |coord: &str, source: i32, dest: usize| -> Result<i32> {
            let n: i32 = coord.parse().map_err(|_| "invalid mouse position")?;
            if !(0..source).contains(&n) {
                return Err("mouse outside picture".into());
            }
            Ok((n as i64 * dest as i64 / source as i64) as i32)
        };
        let (x, y) = (scale(x, w, width)?, scale(y, h, height)?);
        s.mouse(x, y, 0, 0);
        let mask: u8 = buttons.parse().map_err(|_| "invalid mouse buttons")?;
        for i in 0..3 {
            if (mask ^ *last) & (1 << i) != 0 {
                s.click(x, y, i, mask & (1 << i) != 0);
            }
        }
        *last = mask;
        Ok(())
    }

    pub fn play(
        &self,
        s: &mut Session,
        reader: &Reader,
        script: &str,
        end: u64,
        file: &str,
        prefix: &Path,
    ) -> Result<Vec<u8>> {
        let mut log = String::new();
        let mut anchor = None;
        let mut buttons = 0;
        let mut before = reader.view(s);
        writeln!(log, "boot {} ms, {} looks", s.clock(), s.looks()).unwrap();
        for event in script.lines().chain(std::iter::once(format!("@{end} end").as_str())) {
            let (when, what) = event.split_once(' ').ok_or("missing event")?;
            let wait = if let Some(polls) = when.strip_prefix('~') {
                format!("~{}", number(polls)?)
            } else if let Some(delay) = when.strip_prefix('+') {
                let ms = if let Some(ms) = delay.strip_suffix("ms") {
                    number(ms)?
                } else {
                    self.delay(number(delay)?)?
                };
                format!("+{ms}")
            } else if let Some(at) = when.strip_prefix('@') {
                let tick = number(at)?;
                let (origin, ms) = *anchor.get_or_insert((tick, s.clock()));
                let elapsed = self.delay(tick.checked_sub(origin).ok_or("tick before origin")?)?;
                format!("+{}", elapsed.saturating_sub(s.clock() - ms))
            } else {
                return Err(format!("unknown timing {when}"));
            };
            let mut timer = Script::new(&format!("{wait} mark due"))?;
            if !matches!(s.play(&mut timer, None, Some(1_800_000))?, Halt::Mark(_)) {
                return Err(format!("timed out awaiting {event}"));
            }
            let scene = reader.view(s);
            writeln!(
                log,
                "{} ms, {} looks, {wait}, {event}, before event {}",
                s.clock(),
                s.looks(),
                before.diff(&scene)
            )
            .unwrap();
            before = scene;
            match what.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["key", key] => {
                    if !s.type_key(self.word(key)?) {
                        return Err(format!("no room for {event}"));
                    }
                }
                ["mouse", x, y, b] => self.point(s, x, y, b, &mut buttons)?,
                ["shot", _] | ["end"] => (),
                _ => return Err(format!("unknown event {event}")),
            }
        }
        game::write(&prefix.with_extension("log"), log.as_bytes())?;
        game::keep_picture(&prefix.with_extension("png"), &reader.picture(s))?;
        read_save(s.machine.memory(DISK), file)
    }
}

pub(crate) fn read_save(disk: &[u8], name: &str) -> Result<Vec<u8>> {
    let cut = "truncated FAT16 image";
    let word = |at: usize| -> Result<usize> {
        Ok(u16::from_le_bytes(disk.get(at..at + 2).ok_or(cut)?.try_into().unwrap()) as usize)
    };
    let long = |at: usize| -> Result<usize> {
        Ok(u32::from_le_bytes(disk.get(at..at + 4).ok_or(cut)?.try_into().unwrap()) as usize)
    };
    let partition = long(454)? * 512;
    let sector = word(partition + 11)?;
    let cluster = sector * usize::from(*disk.get(partition + 13).ok_or(cut)?);
    let fat = partition + sector * word(partition + 14)?;
    let length = sector * word(partition + 22)?;
    if cluster == 0 || length == 0 {
        return Err("expected a FAT16 image".into());
    }
    let root = fat + usize::from(disk[partition + 16]) * length;
    let entries = word(partition + 17)?;
    let data = root + (entries * 32).div_ceil(sector) * sector;
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let entry = format!("{stem:<8}{ext:<3}");
    let dir = disk.get(root..root + entries * 32).ok_or(cut)?;
    let index = dir
        .chunks_exact(32)
        .position(|r| r[11] & 0x18 == 0 && r[..11].eq_ignore_ascii_case(entry.as_bytes()))
        .ok_or_else(|| format!("no root file {name} on game disk"))?;
    let at = root + index * 32;
    let mut next = word(at + 26)?;
    let size = long(at + 28)?;
    if size > disk.len() {
        return Err(cut.into());
    }
    let mut contents = Vec::with_capacity(size);
    let mut seen = vec![false; length.min(disk.len()) / 2];
    while contents.len() < size {
        if next < 2 || next >= seen.len() || seen[next] {
            return Err(format!("invalid cluster chain for {name}"));
        }
        seen[next] = true;
        let pos = data + (next - 2) * cluster;
        let take = cluster.min(size - contents.len());
        contents.extend_from_slice(disk.get(pos..pos + take).ok_or(cut)?);
        next = word(fat + next * 2)?;
    }
    Ok(contents)
}
