
use std::ops::Range;
use std::path::Path;

const TOO_SMALL: &str = "the folder does not fit on the blank disk";
const MOST_CLUSTERS: usize = 65524;
const CYLINDER: usize = 255 * 63;

fn dos_name(name: &str) -> Option<(&str, &str)> {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 && dot < name.len() - 1 => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    };
    (name.is_ascii() && stem.len() <= 8 && extension.len() <= 3).then_some((stem, extension))
}

fn clusters_needed(folder: &Path, cluster_size: usize) -> Result<usize, String> {
    let mut count = 0;
    for (name, path, is_file) in listing(folder)? {
        if dos_name(&name).is_none() {
            continue;
        }
        count += if is_file {
            let size = std::fs::metadata(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?.len() as usize;
            size.div_ceil(cluster_size)
        } else {
            ((2 + listing(&path)?.len()) * 32).div_ceil(cluster_size) + clusters_needed(&path, cluster_size)?
        };
    }
    Ok(count)
}

fn grown(blank: &[u8], folder: &Path) -> Result<Vec<u8>, String> {
    let first = u32_at(blank, 454);
    let mut blank = blank.to_vec();
    blank.resize(blank.len().max((first + u32_at(&blank, 458)) * 512), 0);
    let partition = first * 512;
    let (reserved, copies, root_entries) = (u16_at(&blank, partition + 14), blank[partition + 16] as usize, u16_at(&blank, partition + 17));
    let (old_fat, root_sectors) = (u16_at(&blank, partition + 22), (root_entries * 32).div_ceil(512));
    if u16_at(&blank, partition + 11) != 512 || (2..(old_fat * 256)).any(|c| u16_at(&blank, partition + reserved * 512 + c * 2) != 0) {
        return Err("the blank disk cannot be made larger: its sectors are not 512 bytes or it has files on it".to_string());
    }
    let room = (u32_at(&blank, 458) - reserved - copies * old_fat - root_sectors) * 512;
    let fat_for = |clusters: usize| ((clusters + 2) * 2).div_ceil(512);
    let mut layout = None;
    for per_cluster in (0..7).map(|k| 1usize << k) {
        let size = per_cluster * 512;
        let least = clusters_needed(folder, size)? + room / size;
        let cylinders = (first + reserved + copies * fat_for(least) + root_sectors + least * per_cluster).div_ceil(CYLINDER);
        let sectors = cylinders * CYLINDER - first;
        let fat = fat_for((sectors - reserved - root_sectors) / per_cluster);
        let clusters = (sectors - reserved - root_sectors - copies * fat) / per_cluster;
        if clusters <= MOST_CLUSTERS {
            layout = Some((per_cluster, sectors, fat));
            break;
        }
    }
    let (per_cluster, sectors, fat) = layout.ok_or("the folder does not fit on the largest FAT16 disk (2 GB)")?;
    let mut image = vec![0u8; (first + sectors) * 512];
    image[..partition + reserved * 512].copy_from_slice(&blank[..partition + reserved * 512]);
    let (fats, old_root) = (partition + reserved * 512, partition + (reserved + copies * old_fat) * 512);
    for copy in 0..copies {
        image[fats + copy * fat * 512..][..4].copy_from_slice(&blank[fats..fats + 4]);
    }
    let root = fats + copies * fat * 512;
    image[root..root + root_sectors * 512].copy_from_slice(&blank[old_root..old_root + root_sectors * 512]);
    let chs = |lba: usize| {
        let (cylinder, sector) = (lba / CYLINDER, lba % 63 + 1);
        [(lba / 63 % 255) as u8, (sector | (cylinder >> 8) << 6) as u8, cylinder as u8]
    };
    image[447..450].copy_from_slice(&chs(first));
    image[450] = 6;
    image[451..454].copy_from_slice(&chs(first + sectors - 1));
    image[458..462].copy_from_slice(&(sectors as u32).to_le_bytes());
    let boot = partition;
    image[boot + 13] = per_cluster as u8;
    put_u16(&mut image, boot + 19, if sectors < 65536 { sectors } else { 0 });
    put_u16(&mut image, boot + 22, fat);
    put_u16(&mut image, boot + 24, 63);
    put_u16(&mut image, boot + 26, 255);
    image[boot + 32..boot + 36].copy_from_slice(&(if sectors < 65536 { 0 } else { sectors } as u32).to_le_bytes());
    Ok(image)
}

pub type Changed = [(String, Vec<u8>)];

const ENTRY: usize = 32;
const FOLDER: u8 = 0x10;
const LABEL: u8 = 0x08;

fn found(image: &[u8], spans: &[Range<usize>], wanted: &str) -> Option<(usize, usize, bool)> {
    let entries = spans.iter().flat_map(|span| span.clone().step_by(ENTRY));
    let named = |at: usize, bytes: usize| String::from_utf8_lossy(&image[at..at + bytes]).trim_end().to_string();
    let is_it = |at: &usize| {
        let (stem, extension) = (named(*at, 8), named(at + 8, 3));
        let name = if extension.is_empty() { stem } else { format!("{stem}.{extension}") };
        image[at + 11] & LABEL == 0 && name.eq_ignore_ascii_case(wanted)
    };
    let at = entries.take_while(|&at| image[at] != 0).find(is_it)?;
    Some((u16_at(image, at + 26), u32_at(image, at + 28), image[at + 11] & FOLDER != 0))
}

pub fn spans_of(image: &[u8], name: &str) -> Option<Vec<Range<usize>>> {
    let partition = u32_at(image, 454) * 512;
    let (per_cluster, reserved, copies) = (image[partition + 13] as usize * 512, u16_at(image, partition + 14), image[partition + 16] as usize);
    let fat = partition + reserved * 512;
    let root = fat + copies * u16_at(image, partition + 22) * 512;
    let data = root + u16_at(image, partition + 17) * ENTRY;
    let chain = |first: usize| {
        let clusters = std::iter::successors(Some(first), |&cluster| Some(u16_at(image, fat + cluster * 2))).take_while(|cluster| (2..0xFFF8).contains(cluster));
        clusters.map(|cluster| data + (cluster - 2) * per_cluster).map(|at| at..at + per_cluster).collect::<Vec<_>>()
    };
    let (mut folder, mut names) = (vec![root..data], name.split(['/', '\\']).peekable());
    while let Some(name) = names.next() {
        let (first, bytes, is_folder) = found(image, &folder, name)?;
        folder = chain(first);
        if names.peek().is_none() && !is_folder {
            let mut left = bytes;
            for span in &mut folder {
                span.end = span.start + left.min(per_cluster);
                left -= span.len();
            }
            return Some(folder);
        }
    }
    None
}

pub fn write_into(image: &mut [u8], name: &str, at: usize, bytes: &[u8]) -> Result<(), String> {
    let spans = spans_of(image, name).ok_or(format!("{name} is not on the disk"))?;
    let all: Vec<usize> = spans.into_iter().flatten().skip(at).take(bytes.len()).collect();
    if all.len() != bytes.len() {
        return Err(format!("{name} is shorter than {:X}", at + bytes.len()));
    }
    all.into_iter().zip(bytes).for_each(|(at, byte)| image[at] = *byte);
    Ok(())
}

pub fn sectors_apart(from: &[u8], to: &[u8]) -> Vec<(u64, Vec<u8>)> {
    from.chunks(512).zip(to.chunks(512)).enumerate().filter(|(_, (from, to))| from != to).map(|(i, (_, to))| (i as u64 * 512, to.to_vec())).collect()
}

pub fn for_folder(blank: &[u8], folder: &Path, changed: &Changed) -> Result<Vec<u8>, String> {
    match from_folder(blank, folder, changed) {
        Err(why) if why == TOO_SMALL => from_folder(&grown(blank, folder)?, folder, changed),
        made => made,
    }
}

fn u16_at(image: &[u8], at: usize) -> usize {
    u16::from_le_bytes([image[at], image[at + 1]]) as usize
}

fn u32_at(image: &[u8], at: usize) -> usize {
    u32::from_le_bytes([image[at], image[at + 1], image[at + 2], image[at + 3]]) as usize
}

fn put_u16(image: &mut [u8], at: usize, value: usize) {
    image[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
}

struct Disk {
    image: Vec<u8>,
    cluster_size: usize,
    fat: usize,
    fat_copies: usize,
    fat_size: usize,
    data: usize,
    cluster_end: usize,
}

impl Disk {
    fn allocate(&mut self, count: usize) -> Result<Vec<usize>, String> {
        let free: Vec<usize> =
            (2..self.cluster_end).filter(|&cluster| u16_at(&self.image, self.fat + cluster * 2) == 0).take(count).collect();
        if free.len() != count {
            return Err(TOO_SMALL.to_string());
        }
        for (place, &cluster) in free.iter().enumerate() {
            let next = if place + 1 < count { free[place + 1] } else { 0xffff };
            for copy in 0..self.fat_copies {
                put_u16(&mut self.image, self.fat + copy * self.fat_size + cluster * 2, next);
            }
        }
        Ok(free)
    }

    fn cluster_at(&self, cluster: usize) -> usize {
        self.data + (cluster - 2) * self.cluster_size
    }

    fn entry(&mut self, at: usize, stem: &str, extension: &str, attribute: u8, start: usize, size: usize) {
        let image = &mut self.image;
        image[at..at + 32].fill(0);
        image[at..at + 11].fill(b' ');
        image[at..at + stem.len()].copy_from_slice(stem.to_ascii_uppercase().as_bytes());
        image[at + 8..at + 8 + extension.len()].copy_from_slice(extension.to_ascii_uppercase().as_bytes());
        image[at + 11] = attribute;
        put_u16(image, at + 24, 0x5821);
        put_u16(image, at + 26, start);
        image[at + 28..at + 32].copy_from_slice(&(size as u32).to_le_bytes());
    }

    fn put_file(&mut self, at: usize, stem: &str, extension: &str, content: &[u8]) -> Result<(), String> {
        let free = self.allocate(content.len().div_ceil(self.cluster_size))?;
        for (place, &cluster) in free.iter().enumerate() {
            let piece = &content[place * self.cluster_size..content.len().min((place + 1) * self.cluster_size)];
            let to = self.cluster_at(cluster);
            self.image[to..to + piece.len()].copy_from_slice(piece);
        }
        self.entry(at, stem, extension, 0x20, free.first().copied().unwrap_or(0), content.len());
        Ok(())
    }

    fn put_folder(&mut self, folder: &Path, slots: &[usize], own: usize, inside: &str, changed: &Changed) -> Result<(), String> {
        let mut slots = slots.iter();
        let full = || "the folder has more files than its directory on the blank disk holds";
        let same = |known: &str, name: &str| known.replace('\\', "/").eq_ignore_ascii_case(&format!("{inside}{name}"));
        for (name, path, is_file) in listing(folder)? {
            let Some((stem, extension)) = dos_name(&name) else { continue };
            let &at = slots.next().ok_or_else(full)?;
            if is_file {
                let content = match changed.iter().find(|(known, _)| same(known, &name)) {
                    Some((_, content)) => content.clone(),
                    None => std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?,
                };
                self.put_file(at, stem, extension, &content)?;
            } else {
                let below = format!("{inside}{name}/");
                let entries = 2 + listing(&path)?.len() + added(&path, &below, changed)?.len();
                let free = self.allocate((entries * 32).div_ceil(self.cluster_size))?;
                for &cluster in &free {
                    let to = self.cluster_at(cluster);
                    self.image[to..to + self.cluster_size].fill(0);
                }
                self.entry(at, stem, extension, 0x10, free[0], 0);
                let places: Vec<usize> = free.iter().flat_map(|&c| (0..self.cluster_size / 32).map(move |i| (c, i)))
                    .map(|(c, i)| self.cluster_at(c) + i * 32).collect();
                self.entry(places[0], ".", "", 0x10, free[0], 0);
                self.entry(places[1], "..", "", 0x10, own, 0);
                self.put_folder(&path, &places[2..], free[0], &below, changed)?;
            }
        }
        for (name, content) in added(folder, inside, changed)? {
            let (stem, extension) = dos_name(&name).ok_or(format!("{name} is no name for a file of DOS"))?;
            let &at = slots.next().ok_or_else(full)?;
            self.put_file(at, stem, extension, &content)?;
        }
        Ok(())
    }
}

fn added(folder: &Path, inside: &str, changed: &Changed) -> Result<Vec<(String, Vec<u8>)>, String> {
    let known = listing(folder)?;
    let mut new = Vec::new();
    for (name, content) in changed {
        let name = name.replace('\\', "/");
        let Some(own) = name.get(..inside.len()).filter(|start| start.eq_ignore_ascii_case(inside)).map(|_| &name[inside.len()..]) else { continue };
        if !own.contains('/') && !known.iter().any(|known| known.0.eq_ignore_ascii_case(own)) {
            new.push((own.to_string(), content.clone()));
        }
    }
    Ok(new)
}

fn listing(folder: &Path) -> Result<Vec<(String, std::path::PathBuf, bool)>, String> {
    let cannot = |e: std::io::Error| format!("cannot read the folder {}: {e}", folder.display());
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(cannot)? {
        let entry = entry.map_err(cannot)?;
        let kind = std::fs::metadata(entry.path()).map_err(cannot)?;
        if kind.is_file() || kind.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            found.push((name.to_lowercase(), name, entry.path(), kind.is_file()));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, name, path, is_file)| (name, path, is_file)).collect())
}

fn from_folder(blank: &[u8], folder: &Path, changed: &Changed) -> Result<Vec<u8>, String> {
    if blank.len() < 512 {
        return Err("the blank disk image is too short to be a disk".to_string());
    }
    let mut image = blank.to_vec();
    let (first_sector, sectors) = (u32_at(&image, 454), u32_at(&image, 458));
    let full = (first_sector + sectors) * 512;
    if image.len() < full {
        image.resize(full, 0);
    }
    let partition = first_sector * 512;
    if partition + 512 > image.len() {
        return Err("the blank disk image has no partition".to_string());
    }
    let sector_size = u16_at(&image, partition + 11);
    let cluster_size = sector_size * image[partition + 13] as usize;
    let fat = partition + u16_at(&image, partition + 14) * sector_size;
    let fat_copies = image[partition + 16] as usize;
    let root_entries = u16_at(&image, partition + 17);
    let fat_size = u16_at(&image, partition + 22) * sector_size;
    if cluster_size == 0 || fat_size == 0 {
        return Err("the blank disk image is not a FAT16 disk".to_string());
    }
    let root = fat + fat_copies * fat_size;
    let data = root + (root_entries * 32).div_ceil(sector_size) * sector_size;
    if data > image.len() {
        return Err("the blank disk image is not a FAT16 disk".to_string());
    }
    let cluster_end = (image.len() - data) / cluster_size + 2;
    let slots: Vec<usize> = (0..root_entries).filter(|slot| matches!(image[root + slot * 32], 0 | 0xe5)).map(|slot| root + slot * 32).collect();
    let mut disk = Disk { image, cluster_size, fat, fat_copies, fat_size, data, cluster_end };
    disk.put_folder(folder, &slots, 0, "", changed)?;
    Ok(disk.image)
}
