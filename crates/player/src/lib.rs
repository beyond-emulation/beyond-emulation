mod archive;
mod chain;
mod observe;
mod reach;
mod route;
mod scripts;
mod transfer;

use game::{Game, Line};
use observe::Reader;
use route::{Action, Route, Stretch};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use session::{Moment, Session};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, String>;

const HELP: &str = "port play-auto GAME [ACTION]
  reach \"SCENE\" [--name NAME] [--calls N]  screen-driven cold play
  compare NAME [--kinds run [--snapshot MS]]  twenty equal-time controls and optional tapes
  replay NAME twice          check a reach recording twice from cold
  start [off|on] [HOW]       cold from the shipped disk, default off
  look [--picture FILE.png]  show the dots, text, values and changes
  press KEY [HELD_MS [AFTER_MS]] | press wait MS | press \"+MS press KEY; ...\"
  mark NAME | back NAME | back start | tree
  goal NAME \"FIELD >= NUMBER && text WORDS\" | abandon
  do SCRIPT                  run play/scripts.toml
  replay NAME [both|off|on]  cold replay a saved route
  chain NAME FROM [TO]       play goals from the last earned disk mark
  archive NAME [DRIVER]      convert timed data on the kit core, or run a trusted external driver
No action means look. The first command starts the game if needed.
A goal saves automatically when reached. Back to its start counts another try.";

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let raw = game::read(path)?;
    toml::from_str(std::str::from_utf8(&raw).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, data: &impl Serialize) -> Result<()> {
    game::write(path, toml::to_string(data).map_err(|e| e.to_string())?.as_bytes())
}

fn valid(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 96
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err("names need 1 to 96 letters, digits, underscores or hyphens".into());
    }
    Ok(())
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

#[derive(Serialize, Deserialize)]
struct Goal {
    name: String,
    condition: String,
}

#[derive(Serialize, Deserialize)]
struct State {
    route: Route,
    started: f64,
    tries: u32,
    armed: Option<Goal>,
    actions: Vec<Action>,
    slot: bool,
}

impl State {
    fn new(route: Route) -> Self {
        Self {
            route,
            started: now(),
            tries: 1,
            armed: None,
            actions: vec![],
            slot: false,
        }
    }
    fn goal(&self) -> &str {
        self.armed.as_ref().map_or("", |a| a.condition.as_str())
    }
    fn minutes(&self) -> f64 {
        ((now() - self.started) / 60.).max(0.)
    }
    fn book(&self, passed: bool, parent: &str) -> Result<()> {
        if let Some(a) = &self.armed {
            game::book(&Line {
                game: &self.route.game,
                work: "play",
                name: &a.name,
                minutes: self.minutes(),
                passed,
                note: &format!(
                    "tries={} from={} goal={} seconds={:.2}",
                    self.tries,
                    parent,
                    a.condition,
                    self.minutes() * 60.
                ),
            })?;
        }
        Ok(())
    }
}

struct Files {
    base: PathBuf,
}

impl Files {
    fn route(&self, name: &str) -> PathBuf {
        self.base.join(format!("mark-{name}.toml"))
    }
    fn moment(&self, name: &str) -> PathBuf {
        self.base.join(format!("mark-{name}.moment"))
    }
    fn live(&self, slot: bool) -> PathBuf {
        self.base.join(if slot { "a.moment" } else { "b.moment" })
    }
    fn state(&self) -> PathBuf {
        self.base.join("state.toml")
    }

    fn free(&self, name: &str) -> Result<()> {
        valid(name)?;
        if name.eq_ignore_ascii_case("start") || self.route(name).exists() {
            return Err(format!("mark {name} already exists, choose another name or use back"));
        }
        Ok(())
    }

    fn load(&self, game: &Game, path: &Path) -> Result<Session> {
        game.load(&Moment::from_bytes(&game::read(path)?)?)
    }

    fn tree(&self) -> Result<()> {
        if self.base.exists() {
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&self.base).map_err(|e| e.to_string())? {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().is_some_and(|v| v == "toml")
                    && path.file_stem().unwrap().to_string_lossy().starts_with("mark-")
                {
                    let route: Route = read(&path)?;
                    names.push(format!(
                        "start -> {}",
                        route
                            .stops
                            .iter()
                            .map(|s| s.name.as_str())
                            .collect::<Vec<_>>()
                            .join(" -> ")
                    ));
                }
            }
            names.sort();
            for line in names {
                println!("{line}");
            }
            if self.state().exists() {
                let state: State = read(&self.state())?;
                println!(
                    "current {} + {} actions, try {} {}",
                    state.route.tip(),
                    state.actions.len(),
                    state.tries,
                    state.goal()
                );
            }
        }
        Ok(())
    }

    fn checkpoint(
        &self,
        state: &mut State,
        s: &mut Session,
        reader: &Reader,
        name: &str,
        reached: bool,
    ) -> Result<()> {
        self.free(name)?;
        let minutes = state.minutes();
        let goal = if reached {
            state.goal().to_owned()
        } else {
            String::new()
        };
        let stop = Stretch {
            name: name.to_owned(),
            goal,
            minutes,
            tries: state.tries,
            actions: std::mem::take(&mut state.actions),
            end: reader.view(s),
        };
        let parent = state.route.tip().to_owned();
        state.route.stops.push(stop);
        let path = self.route(name);
        let data = toml::to_string(&state.route).map_err(|e| e.to_string())?;
        game::write(&self.moment(name), &s.save()?.to_bytes())?;
        game::write(&path, data.as_bytes())?;
        if reached {
            state.book(true, &parent)?;
            state.armed = None;
        }
        println!(
            "kept {parent} -> {name} at {} ms, {} tries, {minutes:.3} minutes, {}",
            s.clock(),
            state.tries,
            path.display()
        );
        state.tries = 1;
        state.started = now();
        Ok(())
    }
}

fn mode(t: &str) -> Result<bool> {
    match t {
        "off" => Ok(false),
        "on" => Ok(true),
        _ => Err("expected off or on".into()),
    }
}

fn run(game: &Game, args: &[String]) -> Result<bool> {
    match args {
        [action, scene, options @ ..] if action == "reach" => return reach::seek(game, scene, options),
        [action, name, options @ ..] if action == "compare" => return reach::compare(game, name, options),
        [action, name, options @ ..] if action == "replay" && reach::recorded(game, name) =>
            return reach::replay(game, name, options),
        _ => (),
    }
    let files = Files {
        base: game.out.join("player"),
    };
    let reader = Reader::new(game)?;
    let cmd = args.first().map_or("look", String::as_str);
    let rest = args.get(1..).unwrap_or_default();
    match (cmd, rest) {
        ("tree", []) => {
            files.tree()?;
            return Ok(true);
        }
        ("archive", [name]) => return archive::run(game, &reader, name, None),
        ("archive", [name, driver]) => return archive::run(game, &reader, name, Some(Path::new(driver))),
        ("chain", [name, range @ ..]) if (1..=2).contains(&range.len()) =>
            return chain::run(game, &reader, name, Some(range), "off"),
        ("replay", [name, options @ ..]) if options.len() <= 1 => {
            valid(name)?;
            let local = files.route(name);
            if !local.exists() && game.path(&format!("play/{name}.chain")).is_file() {
                return chain::run(game, &reader, name, None, options.first().map_or("both", String::as_str));
            }
            let path = if local.exists() {
                local
            } else {
                game.path(&format!("play/{name}.route.toml"))
            };
            let route: Route = read(&path)?;
            if route.tip() != name || route.stops.is_empty() {
                return Err("route name or length differs".into());
            }
            let selection = options.first().map_or("both", String::as_str);
            if selection != "both" {
                return route.replay(game, &reader, mode(selection)?);
            }
            let off = route.replay(game, &reader, false);
            let on = route.replay(game, &reader, true);
            return Ok(off? && on?);
        }
        _ => (),
    }
    let mut existing = if files.state().exists() {
        Some(read::<State>(&files.state())?)
    } else {
        None
    };
    let slot = existing.as_ref().is_some_and(|state| state.slot);
    let (mut state, mut s) = if cmd == "back" {
        let [name] = rest else { return Err("back NAME".into()) };
        valid(name)?;
        let old = existing.take().ok_or("no current route")?;
        let (route, machine) = if name == "start" {
            let mut machine = route::cold(game, &old.route.how, old.route.on, vec![])?;
            (
                Route::new(&mut machine, old.route.how.clone(), old.route.on, &reader),
                machine,
            )
        } else {
            (read(&files.route(name))?, files.load(game, &files.moment(name))?)
        };
        let mut state = State::new(route);
        if old.route.tip() == name {
            state.started = old.started;
            state.tries = old.tries + 1;
            state.armed = old.armed;
        } else {
            old.book(false, old.route.tip())?;
        }
        (state, machine)
    } else if cmd == "start" || existing.is_none() {
        let (on, how) = if cmd == "start" {
            if rest.len() > 2 {
                return Err(HELP.into());
            }
            if let Some(old) = &existing {
                old.book(false, old.route.tip())?;
            }
            (
                rest.first().map_or(Ok(false), |t| mode(t))?,
                rest.get(1).cloned().unwrap_or_default(),
            )
        } else {
            (false, String::new())
        };
        let mut machine = route::cold(game, &how, on, vec![])?;
        (State::new(Route::new(&mut machine, how, on, &reader)), machine)
    } else {
        (existing.take().unwrap(), files.load(game, &files.live(slot))?)
    };
    let mut passed = true;
    match (cmd, rest) {
        ("start" | "back", _) => (),
        ("look", _) => {
            let shot = match rest {
                [] => None,
                [flag, file] if flag == "--picture" => Some(Path::new(file)),
                _ => return Err("look [--picture FILE.png]".into()),
            };
            reader.look(&mut s, &files.base.join("last.toml"), shot)?;
            if files.state().is_file() {
                return Ok(true);
            }
        }
        ("mark", [name]) => files.checkpoint(&mut state, &mut s, &reader, name, false)?,
        ("goal", [name, expr @ ..]) if !expr.is_empty() => {
            files.free(name)?;
            if state.armed.is_some() {
                return Err("finish or abandon the active goal".into());
            }
            let condition = expr.join(" ");
            reader.validate(&condition)?;
            state.armed = Some(Goal {
                name: name.clone(),
                condition,
            });
        }
        ("abandon", []) => {
            state.book(false, state.route.tip())?;
            state.armed = None;
        }
        ("press", _) => {
            let action = route::drive(&reader, &mut s, route::keys(rest)?, state.goal(), None)?;
            state.actions.push(action);
        }
        ("do", [name]) => {
            let test = state.goal().to_string();
            passed = scripts::run(game, &reader, &mut s, name, &test, &mut state.actions)?;
        }
        _ => return Err(HELP.into()),
    }
    if let Some(a) = &state.armed {
        if reader.matches(&mut s, &a.condition) {
            let name = a.name.clone();
            println!("goal {name} met: {}", a.condition);
            files.checkpoint(&mut state, &mut s, &reader, &name, true)?;
        } else {
            println!("seeking {}: {}", a.name, a.condition);
        }
    }
    state.slot = !slot;
    game::write(&files.live(state.slot), &s.save()?.to_bytes())?;
    write(&files.state(), &state)?;
    println!(
        "{} ms, from {}, {} actions, try {}",
        s.clock(),
        state.route.tip(),
        state.actions.len(),
        state.tries
    );
    Ok(passed)
}

pub fn command(args: &[String]) -> i32 {
    if args.len() < 2 || args.iter().skip(1).any(|a| a == "--help") {
        println!("{HELP}");
        return if args.len() < 2 { 2 } else { 0 };
    }
    match Game::open(&args[1]).and_then(|game| run(&game, &args[2..])) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("play-auto: {e}");
            2
        }
    }
}
