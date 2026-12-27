use std::path::Path;

pub struct Entry {
    pub name: String,
    pub bytes: Vec<u8>,
}

fn word(all: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(all.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn long(all: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?) as usize)
}

const LARGEST: usize = 64 << 20;

pub fn read(path: &Path, wanted: impl Fn(&str) -> bool) -> Result<Vec<Entry>, String> {
    let all = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let broken = || format!("{} is not a zip file this program can read.", path.display());
    let end = (0..all.len().saturating_sub(21)).rev().take(70_000).find(|&at| all[at..].starts_with(b"PK\x05\x06")).ok_or_else(broken)?;
    let count = word(&all, end + 10).ok_or_else(broken)?;
    let mut at = long(&all, end + 16).ok_or_else(broken)?;
    let mut found = Vec::new();
    for _ in 0..count {
        let entry = (|| {
            if long(&all, at)? != 0x02014b50 {
                return None;
            }
            let (method, packed, size) = (word(&all, at + 10)?, long(&all, at + 20)?, long(&all, at + 24)?);
            let (name, extra, note) = (word(&all, at + 28)?, word(&all, at + 30)?, word(&all, at + 32)?);
            let local = long(&all, at + 42)?;
            let text = String::from_utf8_lossy(all.get(at + 46..at + 46 + name)?).replace('\\', "/");
            Some((at + 46 + name + extra + note, method, packed, size, local, text))
        })();
        let (next, method, packed, size, local, name) = entry.ok_or_else(broken)?;
        at = next;
        if name.ends_with('/') || size > LARGEST || !wanted(&name) {
            continue;
        }
        let bytes = (|| {
            let from = local + 30 + word(&all, local + 26)? + word(&all, local + 28)?;
            let raw = all.get(from..from + packed)?;
            match method {
                0 => Some(raw.to_vec()),
                8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, size).ok(),
                _ => None,
            }
        })();
        found.push(Entry { name, bytes: bytes.ok_or_else(broken)? });
    }
    Ok(found)
}
