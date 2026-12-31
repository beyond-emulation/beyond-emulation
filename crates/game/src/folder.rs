use crate::lend::lent;
use crate::script;
use crate::store::{games, read, store, write};
use machine::{disk, sha256, Host, Machine, Start, DISK};
use session::{Change, Moment, Origin, Parts, Session};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use toml::{Table, Value};

const KNOWN: [&str; 9] = ["title", "files", "parts", "up", "settings", "joysticks", "start", "points", "script"];

const USUAL_CORE: &str = "dosbox.wbx";
const RECORDING_CORE: &str = "recording.wbx";

pub type Offered = Vec<(Box<dyn Change>, bool)>;
pub type Maker = fn(&Game) -> Result<Offered, String>;
type Core = Arc<(Vec<u8>, String)>;

static MAKERS: Mutex<Vec<Maker>> = Mutex::new(Vec::new());
static CORES: Mutex<Option<HashMap<PathBuf, Core>>> = Mutex::new(None);

pub fn offer(maker: Maker) {
    MAKERS.lock().unwrap().push(maker);
}

#[derive(Clone, Debug, Default)]
pub struct How {
    pub command: String,
    pub cycles: Option<u32>,
    pub settings: String,
}

pub struct Game {
    pub name: String,
    pub folder: PathBuf,
    pub title: String,
    pub files: PathBuf,
    pub up: String,
    pub out: PathBuf,
    pub starts: BTreeMap<String, How>,
    pub told: Table,
    patterns: Vec<String>,
    settings: String,
    joysticks: [bool; 2],
}

#[derive(Clone, Default)]
pub struct With<'a> {
    pub how: &'a str,
    pub changed: Vec<(String, Vec<u8>)>,
    pub disk: Option<Vec<u8>>,
    pub core: Option<PathBuf>,
    pub bare: bool,
}

fn fits(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (None, None) => true,
        (Some((b'*', rest)), _) => {
            let most = name.iter().position(|&letter| letter == b'/').unwrap_or(name.len());
            (0..=most).any(|skip| fits(rest, &name[skip..]))
        }
        (Some((b'?', rest)), Some((&letter, after))) => letter != b'/' && fits(rest, after),
        (Some((wanted, rest)), Some((letter, after))) => wanted.eq_ignore_ascii_case(letter) && fits(rest, after),
        _ => false,
    }
}

fn listing(folder: &Path, inside: &str, to: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("cannot read the folder {}: {e}", folder.display());
    for entry in std::fs::read_dir(folder).map_err(cannot)? {
        let path = entry.map_err(cannot)?.path();
        let name = format!("{inside}{}", path.file_name().unwrap_or_default().to_string_lossy());
        if path.is_dir() {
            listing(&path, &format!("{name}/"), to)?;
        } else {
            to.push((name, path));
        }
    }
    Ok(())
}

fn how(table: &Table, wrong: &dyn Fn(&str) -> String) -> Result<How, String> {
    let text = |key: &str| table.get(key).map_or(Ok(""), |value| value.as_str().ok_or(wrong(&format!("{key} is no text"))));
    let cycles = table.get("cycles").map(|value| value.as_integer().and_then(|cycles| u32::try_from(cycles).ok()).ok_or(wrong("cycles is no number")));
    Ok(How { command: text("command")?.to_string(), cycles: cycles.transpose()?, settings: text("settings")?.to_string() })
}

fn core_at(path: &Path) -> Result<Core, String> {
    let mut cores = CORES.lock().map_err(|e| e.to_string())?;
    let cores = cores.get_or_insert_with(HashMap::new);
    if let Some(core) = cores.get(path) {
        return Ok(core.clone());
    }
    let core = read(path)?;
    let print = sha256::hex(&core);
    Ok(cores.entry(path.to_path_buf()).or_insert(Arc::new((core, print))).clone())
}

fn usual_core() -> PathBuf {
    let cores = store().join("core");
    match std::env::var("PORTKIT_CORE") {
        Ok(name) if name.contains(['/', '\\']) => PathBuf::from(name),
        Ok(name) if !name.is_empty() => cores.join(format!("{}.wbx", name.trim_end_matches(".wbx"))),
        _ => cores.join(USUAL_CORE),
    }
}

pub fn recording_core() -> PathBuf {
    store().join("core").join(RECORDING_CORE)
}

fn core_of(print: &str) -> Result<Core, String> {
    let usual = core_at(&usual_core())?;
    if print.is_empty() || usual.1 == print {
        return Ok(usual);
    }
    let kept = Game::core_file(&store().join("core"), print);
    core_at(&kept.ok_or_else(|| format!("the moment was saved with another core, {print}, and the store has none of that print"))?)
}

impl Game {
    pub fn core_file(cores: &Path, print: &str) -> Option<PathBuf> {
        let known = [&format!("{print}.wbx"), USUAL_CORE, RECORDING_CORE].map(|name| cores.join(name));
        known.into_iter().find(|path| path.is_file() && core_at(path).is_ok_and(|core| core.1 == print))
    }

    pub fn open(name: &str) -> Result<Game, String> {
        let folder = if Path::new(name).join("game.toml").is_file() { PathBuf::from(name) } else { games()?.join(name) };
        let path = folder.join("game.toml");
        let wrong = |why: &str| format!("{}: {why}", path.display());
        let text = String::from_utf8(read(&path)?).map_err(|e| wrong(&e.to_string()))?;
        let told: Table = text.parse().map_err(|e: toml::de::Error| wrong(&e.to_string()))?;
        if let Some(unknown) = told.keys().find(|key| !KNOWN.contains(&key.as_str())) {
            return Err(wrong(&format!("{unknown} is not known; known are {}", KNOWN.join(", "))));
        }
        let text = |key: &str| told.get(key).and_then(Value::as_str).ok_or(wrong(&format!("{key} is missing or no text")));
        let patterns = told.get("parts").and_then(Value::as_array).ok_or(wrong("parts is missing or no list"))?;
        let patterns = patterns.iter().filter_map(|pattern| Some(pattern.as_str()?.replace('\\', "/"))).collect();
        let main = told.get("start").and_then(Value::as_table).ok_or(wrong("[start] is missing"))?;
        let mut starts = BTreeMap::from([(String::new(), how(main, &wrong)?)]);
        for (name, other) in main {
            if let Value::Table(other) = other {
                starts.insert(name.clone(), how(other, &wrong)?);
            }
        }
        let joysticks = told.get("joysticks").map_or(Some(0), Value::as_integer).ok_or(wrong("joysticks is no number"))?;
        let full = std::path::absolute(&folder).map_err(|e| wrong(&e.to_string()))?;
        let name = full.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let out = match std::env::var_os("PORTKIT_OUT") {
            Some(out) => PathBuf::from(out),
            None => full.parent().and_then(Path::parent).ok_or(wrong("no folder above the game folders"))?.join("out"),
        };
        Ok(Game {
            title: text("title")?.to_string(),
            files: store().join("games").join(text("files")?),
            up: text("up")?.to_ascii_uppercase(),
            settings: told.get("settings").and_then(Value::as_str).unwrap_or_default().to_string(),
            out: out.join(&name),
            joysticks: [joysticks > 0, joysticks > 1],
            folder: full,
            name,
            starts,
            patterns,
            told,
        })
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.folder.join(file)
    }

    pub fn data(&self, file: &str) -> Result<Option<Table>, String> {
        let path = self.path(file);
        if !path.is_file() {
            return Ok(None);
        }
        let text = String::from_utf8(read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        text.parse().map(Some).map_err(|e: toml::de::Error| format!("{}: {e}", path.display()))
    }

    pub fn programs(&self, changed: &disk::Changed) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut files = Vec::new();
        listing(&self.files, "", &mut files)?;
        let is_part = |name: &str| self.patterns.iter().any(|pattern| fits(pattern.as_bytes(), name.as_bytes()));
        let changed: Vec<(String, &Vec<u8>)> = changed.iter().map(|(name, data)| (name.replace('\\', "/"), data)).collect();
        let is_changed = |name: &str| changed.iter().any(|other| other.0.eq_ignore_ascii_case(name));
        let mut programs = Vec::new();
        for (name, path) in files.into_iter().filter(|(name, _)| is_part(name) && !is_changed(name)) {
            programs.push((name, read(&path)?));
        }
        programs.extend(changed.iter().filter(|(name, _)| is_part(name)).map(|(name, data)| (name.clone(), data.to_vec())));
        Ok(programs)
    }

    pub fn parts(&self, changed: &disk::Changed) -> Result<Parts, String> {
        let parts = Parts::new(self.programs(changed)?);
        let Some(told) = self.told.get("script") else { return Ok(parts) };
        let wrong = |why: String| format!("{}, script: {why}", self.path("game.toml").display());
        let told = told.as_table().ok_or_else(|| wrong("it is no table".to_string()))?;
        let file = script::file(told).map_err(wrong)?;
        let data = match changed.iter().find(|(name, _)| name.eq_ignore_ascii_case(file)) {
            Some((_, data)) => data.clone(),
            None => read(&self.files.join(file))?,
        };
        parts.with_script(script::interpreter(told, data).map_err(wrong)?).map_err(wrong)
    }

    fn settings(&self, how: &How) -> Result<String, String> {
        let base = String::from_utf8(read(&store().join("core/settings.conf"))?).map_err(|e| e.to_string())?;
        let lines = |text: &str| if text.trim().is_empty() { String::new() } else { format!("{}\n", text.trim()) };
        let joysticks = if self.joysticks[0] { "[joystick]\njoysticktype=2axis\n" } else { "" };
        let speed = how.cycles.map_or(String::new(), |cycles| format!("[cpu]\ncycles=fixed {cycles}\n"));
        let own = [lines(&self.settings), lines(&how.settings)].concat();
        Ok(format!("{base}{own}{joysticks}{speed}[autoexec]\n@echo off\nimgmount c HardDiskDrive.img\nc:\n{}\n", how.command.trim()))
    }

    fn disk(&self, changed: &disk::Changed) -> Result<Vec<u8>, String> {
        disk::for_folder(&read(&store().join("core/blank.img"))?, &self.files, changed)
    }

    pub fn start(&self, how: &str) -> Result<Session, String> {
        self.start_with(&With { how, ..With::default() })
    }

    pub fn start_with(&self, with: &With) -> Result<Session, String> {
        let how = self.starts.get(with.how).ok_or_else(|| {
            let known: Vec<&str> = self.starts.keys().filter(|name| !name.is_empty()).map(String::as_str).collect();
            format!("{} has no start named {}; there are: {}", self.name, with.how, known.join(", "))
        })?;
        let mut disk = self.disk(&with.changed)?;
        let mut sectors = Vec::new();
        if let Some(whole) = &with.disk {
            if whole.len() != disk.len() {
                return Err(format!("the disk given has {} bytes, the disk of {} has {}", whole.len(), self.name, disk.len()));
            }
            sectors = disk::sectors_apart(&disk, whole);
            disk.clone_from(whole);
        }
        let origin = Origin { game: self.name.clone(), settings: self.settings(how)?, joysticks: self.joysticks, changed: with.changed.clone(), sectors, ..Origin::default() };
        self.session(&disk, origin, with)
    }

    fn session(&self, disk: &[u8], origin: Origin, with: &With) -> Result<Session, String> {
        let host = Host::at(&store().join("core/waterboxhost.dll"))?;
        let core = match &with.core {
            Some(path) => core_at(path)?,
            None => core_of(&origin.core)?,
        };
        let machine = Machine::start(host, &Start { core: &core.0, disk, settings: &origin.settings, joysticks: origin.joysticks })?;
        let parts = self.parts(&origin.changed)?;
        let origin = Origin { core: core.1.clone(), disk: sha256::hex(disk), ..origin };
        let mut session = Session::new(machine, parts, &self.up, origin);
        if !with.bare {
            let mut makers: Vec<Maker> = vec![lent];
            makers.extend(MAKERS.lock().map_err(|e| e.to_string())?.iter());
            for (change, on) in makers.iter().map(|maker| maker(self)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten() {
                session.add(change, on)?;
            }
        }
        Ok(session)
    }

    pub fn load(&self, moment: &Moment) -> Result<Session, String> {
        self.load_with(moment, &With::default())
    }

    pub fn load_with(&self, moment: &Moment, with: &With) -> Result<Session, String> {
        let (session, unread) = self.load_what_fits(moment, with)?;
        unread.into_iter().next().map_or(Ok(session), Err)
    }

    pub fn load_what_fits(&self, moment: &Moment, with: &With) -> Result<(Session, Vec<String>), String> {
        let origin = &moment.origin;
        if origin.game != self.name {
            return Err(format!("the moment belongs to {}, not to {}", origin.game, self.name));
        }
        let mut session = self.session(&self.disk_of(origin)?, origin.clone(), with)?;
        let unread = session.load_what_fits(moment)?;
        Ok((session, unread))
    }

    fn disk_of(&self, origin: &Origin) -> Result<Vec<u8>, String> {
        let mut disk = self.disk(&origin.changed)?;
        for (at, sector) in &origin.sectors {
            let there = disk.get_mut(*at as usize..*at as usize + sector.len()).ok_or("the disk of the moment is larger than the disk of the game")?;
            there.copy_from_slice(sector);
        }
        Ok(disk)
    }

    pub fn left(&self, s: &Session) -> Result<Moment, String> {
        let now = s.machine.memory(DISK);
        let sectors = disk::sectors_apart(&self.disk(&s.origin().changed)?, now);
        let origin = Origin { disk: sha256::hex(now), sectors, ..s.origin().clone() };
        Ok(Moment { origin, session: Vec::new(), machine: Vec::new() })
    }

    pub fn left_disk(&self, left: &Moment) -> Result<Vec<u8>, String> {
        let disk = self.disk_of(&left.origin)?;
        if left.origin.game != self.name || sha256::hex(&disk) != left.origin.disk {
            return Err("the disk was saved with another copy of the game".into());
        }
        Ok(disk)
    }

    pub fn moment_file(&self, name: &str) -> PathBuf {
        if name.contains(['/', '\\']) || name.ends_with(".moment") { PathBuf::from(name) } else { self.out.join(format!("{name}.moment")) }
    }

    pub fn moment(&self, name: &str) -> Result<Moment, String> {
        Moment::from_bytes(&read(&self.moment_file(name))?)
    }

    pub fn keep(&self, name: &str, moment: &Moment) -> Result<(), String> {
        write(&self.moment_file(name), &moment.to_bytes())
    }
}
