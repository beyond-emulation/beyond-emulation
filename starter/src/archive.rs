use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const LARGEST: usize = 64 << 20;
const LONGEST_END: usize = 70_000;

pub struct Entry {
    pub name: String,
    method: usize,
    packed: usize,
    size: usize,
    local: usize,
}

pub struct Archive {
    file: File,
    length: usize,
    broken: String,
    pub entries: Vec<Entry>,
}

fn word(all: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(all.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn long(all: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Archive {
    pub fn open(path: &Path) -> Result<Archive, String> {
        let say = |why: std::io::Error| format!("{}: {why}", path.display());
        let file = File::open(path).map_err(say)?;
        let length = file.metadata().map_err(say)?.len() as usize;
        let mut archive = Archive { file, length, broken: format!("{} is not a zip file this program can read.", path.display()), entries: Vec::new() };
        archive.entries = archive.directory().ok_or_else(|| archive.broken.clone())?;
        Ok(archive)
    }

    fn part(&self, from: usize, length: usize) -> Option<Vec<u8>> {
        if from.checked_add(length)? > self.length {
            return None;
        }
        let mut bytes = vec![0; length];
        (&self.file).seek(SeekFrom::Start(from as u64)).ok()?;
        (&self.file).read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    fn directory(&self) -> Option<Vec<Entry>> {
        let tail = self.part(self.length.saturating_sub(LONGEST_END), self.length.min(LONGEST_END))?;
        let end = (0..tail.len().saturating_sub(21)).rev().find(|&at| tail[at..].starts_with(b"PK\x05\x06"))?;
        let list = self.part(long(&tail, end + 16)?, long(&tail, end + 12)?)?;
        let mut at = 0;
        let mut entries = Vec::new();
        for _ in 0..word(&tail, end + 10)? {
            if long(&list, at)? != 0x02014b50 {
                return None;
            }
            let (name, extra, note) = (word(&list, at + 28)?, word(&list, at + 30)?, word(&list, at + 32)?);
            let entry = Entry {
                name: String::from_utf8_lossy(list.get(at + 46..at + 46 + name)?).replace('\\', "/"),
                method: word(&list, at + 10)?,
                packed: long(&list, at + 20)?,
                size: long(&list, at + 24)?,
                local: long(&list, at + 42)?,
            };
            at += 46 + name + extra + note;
            if !entry.name.ends_with('/') && entry.size <= LARGEST && entry.packed <= LARGEST {
                entries.push(entry);
            }
        }
        Some(entries)
    }

    fn unpacked(&self, entry: &Entry) -> Option<Vec<u8>> {
        let head = self.part(entry.local, 30)?;
        let packed = self.part(entry.local + 30 + word(&head, 26)? + word(&head, 28)?, entry.packed)?;
        match entry.method {
            0 => Some(packed),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, entry.size).ok(),
            _ => None,
        }
    }

    pub fn bytes(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        self.unpacked(entry).ok_or_else(|| self.broken.clone())
    }
}
