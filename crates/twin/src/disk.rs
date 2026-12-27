use crate::{card::number, Result};

pub fn file(image: &[u8], name: &str) -> Result<Vec<u8>> {
    let two = |at| number(image, at, 2).map(|v| v as usize);
    let boot = number(image, 454, 4)? as usize * 512;
    let sector = two(boot + 11)?;
    if !matches!(sector, 512 | 1024 | 2048 | 4096) {
        return Err("bad FAT sector size".into());
    }
    let size = sector * number(image, boot + 13, 1)? as usize;
    let fat = boot + sector * two(boot + 14)?;
    let root = fat + number(image, boot + 16, 1)? as usize * two(boot + 22)? * sector;
    let count = two(boot + 17)?;
    let data = root + (count * 32).div_ceil(sector) * sector;
    let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
    let key = format!("{stem:<8}{ext:<3}").to_ascii_uppercase();
    let entry = image
        .get(root..root + count * 32)
        .ok_or("bad root")?
        .chunks_exact(32)
        .find(|f| &f[..11] == key.as_bytes() && f[11] & 0x18 == 0)
        .ok_or_else(|| format!("{name} missing from disk"))?;
    let length = number(entry, 28, 4)? as usize;
    let mut id = number(entry, 26, 2)? as usize;
    let mut bytes = vec![];
    let mut seen = std::collections::HashSet::new();
    while id < 0xfff8 && length != 0 {
        if !(2..0xfff0).contains(&id) || !seen.insert(id) || bytes.len() >= length || size == 0 {
            return Err(format!("{name}: invalid FAT chain"));
        }
        let start = data + (id - 2) * size;
        bytes.extend_from_slice(image.get(start..start + size).ok_or("cluster past end of disk")?);
        id = two(fat + id * 2)?;
    }
    if bytes.len() < length {
        return Err(format!("{name}: truncated"));
    }
    bytes.truncate(length);
    Ok(bytes)
}
