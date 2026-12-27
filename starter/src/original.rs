use crate::archive::Archive;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

const LIST: &str = include_str!("../original.sha256");
const PROGRAM: &str = "FLAMES.EXE";
const DEEPEST: usize = 5;

pub struct Verdict {
    pub right: BTreeMap<&'static str, Vec<u8>>,
    pub missing: Vec<&'static str>,
    pub different: Vec<&'static str>,
}

impl Verdict {
    pub fn complete(&self) -> bool {
        self.different.is_empty() && self.missing.is_empty()
    }
}

fn listed() -> BTreeMap<&'static str, Vec<&'static str>> {
    let mut all: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    LIST.lines().filter_map(|line| line.split_once("  ")).for_each(|(print, name)| all.entry(name).or_default().push(print));
    all
}

pub fn total() -> usize {
    listed().len()
}

pub fn print_of(bytes: &[u8]) -> String {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, bytes.as_ptr(), bytes.len() as u32, out.as_mut_ptr(), 32) };
    out.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn judge(files: &BTreeMap<String, Vec<u8>>) -> Verdict {
    let mut verdict = Verdict { right: BTreeMap::new(), missing: Vec::new(), different: Vec::new() };
    for (name, prints) in listed() {
        match files.get(&name.to_ascii_uppercase()) {
            None => verdict.missing.push(name),
            Some(bytes) if prints.contains(&print_of(bytes).as_str()) => {
                verdict.right.insert(name, bytes.clone());
            }
            Some(_) => verdict.different.push(name),
        }
    }
    verdict
}

fn programs(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut below = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            below.push(path);
        } else if entry.file_name().eq_ignore_ascii_case(PROGRAM) {
            found.push(folder.to_path_buf());
        }
    }
    if depth > 0 {
        below.iter().for_each(|path| programs(path, depth - 1, found));
    }
}

fn from_folder(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    listed().into_keys().filter_map(|name| fs::read(folder.join(name)).ok().map(|bytes| (name.to_ascii_uppercase(), bytes))).collect()
}

fn from_archive(path: &Path) -> Result<Vec<BTreeMap<String, Vec<u8>>>, String> {
    let archive = Archive::open(path)?;
    let roots: Vec<String> = archive.entries.iter().filter_map(|entry| {
        let name = entry.name.to_ascii_uppercase();
        (name == PROGRAM || name.ends_with(&format!("/{PROGRAM}"))).then(|| name[..name.len() - PROGRAM.len()].to_string())
    }).collect();
    let wanted: Vec<String> = listed().into_keys().map(str::to_ascii_uppercase).collect();
    roots.iter().map(|root| {
        archive.entries.iter().filter_map(|entry| {
            let name = entry.name.to_ascii_uppercase().strip_prefix(root.as_str())?.to_string();
            wanted.contains(&name).then(|| archive.bytes(entry).map(|bytes| (name, bytes)))
        }).collect()
    }).collect()
}

pub fn look_at(place: &Path) -> Result<Verdict, String> {
    let sets = if place.is_dir() {
        let mut found = Vec::new();
        programs(place, DEEPEST, &mut found);
        found.iter().map(|folder| from_folder(folder)).collect()
    } else if place.file_name().is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM)) {
        vec![from_folder(place.parent().unwrap_or(Path::new(".")))]
    } else {
        from_archive(place)?
    };
    sets.iter().map(judge).max_by_key(|verdict| verdict.right.len()).ok_or_else(|| format!("There is no {PROGRAM} in {}.", place.display()))
}

pub fn gone(folder: &Path) -> Vec<&'static str> {
    listed().into_keys().filter(|name| !folder.join(name).is_file()).collect()
}

pub fn put(verdict: &Verdict, folder: &Path) -> Result<(), String> {
    let say = |path: &Path, why: std::io::Error| format!("{}: {why}", path.display());
    let half = folder.with_extension("half");
    if half.is_dir() {
        fs::remove_dir_all(&half).map_err(|e| say(&half, e))?;
    }
    for (name, bytes) in &verdict.right {
        let to = half.join(name);
        fs::create_dir_all(to.parent().unwrap()).map_err(|e| say(&to, e))?;
        fs::write(&to, bytes).map_err(|e| say(&to, e))?;
    }
    if folder.is_dir() {
        fs::remove_dir_all(folder).map_err(|e| say(folder, e))?;
    }
    fs::rename(&half, folder).map_err(|e| say(folder, e))
}
