mod axes;
mod band;
mod bench;
mod book;
pub mod cheats;
mod config;
mod controls;
mod detour;
mod fields;
mod guide;
mod leaves;
mod named;
mod notes;
mod pace;
mod paint;
mod reticle;
mod trail;
mod way;

use book::{whereabouts, Book, Here};
use config::{Action, Config};
use controls::{Control, Flags, Line, Shared};
use fields::{decimal, Fields};
use game::{read, write, Game, Offered};
use session::{Change, Session, World};
pub use leaves::{Card, Leaves, Place};
pub use named::{describe, read_name};
use paint::{Art, Font};
pub use paint::read_art;
use std::collections::BTreeMap;
use std::rc::Rc;
use trail::Trail;
use way::Chart;
use toml_edit::{value, Array, ArrayOfTables, Document, Item, Table};

const FILE: &str = "layer.toml";
const USAGE:&str="port change GAME [list | on NAME | off NAME | add key NAME FROM TO | add number NAME PLACE OLD NEW | bench --screen NAME --screens LIST --script FILE]";

fn source(game: &Game) -> Result<String, String> {
    let path = game.path(FILE);
    if !path.exists() {
        return Ok(String::new());
    }
    String::from_utf8(read(&path)?).map_err(|e| e.to_string())
}

fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map_err(|e| format!("{FILE}: {e}"))
}

fn build(game: &Game, mut cfg: Config) -> Result<Offered, String> {
    if cfg.change.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = Fields::load(game, &cfg.fields)?;
    for spec in &mut cfg.change {
        let Action::Axes { axis, sets, .. } = &mut spec.action else { continue };
        for axis in axis.iter_mut().chain(sets.iter_mut().flat_map(|set| &mut set.axis)) {
            let Some(by) = &axis.by else { continue };
            let hands = cfg.hands.get(by).cloned().ok_or_else(|| format!("{}: no hands named {by}", spec.name))?;
            axis.minus.extend(hands.minus);
            axis.plus.extend(hands.plus);
            axis.plus.extend(hands.buttons.into_iter().map(|button| config::Key(axes::button_name(button))));
            axis.sticks.extend(hands.sticks);
            axis.mute.extend(hands.mute);
            axis.mouse = axis.mouse.take().or(hands.mouse);
            axis.of = axis.of.take().or(hands.of);
            if axis.pace > 0 {
                axis.aim.extend(hands.aim);
            }
        }
    }
    if cfg.change.iter().any(|spec| match &spec.action {
        Action::Panel { lines, .. } => lines.iter().any(|line| line.contains("{named.")),
        _ => false,
    }) {
        fields.names = named::Names::load(game)?;
    }
    let mut flags = BTreeMap::new();
    let mut help = Vec::new();
    let mut pages = Vec::new();
    for spec in &cfg.change {
        if spec.name.trim().is_empty() || flags.insert(spec.name.clone(), Flags::default()).is_some() {
            return Err(format!("empty or repeated change name {}", spec.name));
        }
        help.extend(spec.help_lines().into_iter().map(|(when, text)| Line { change: spec.name.clone(), when, text }));
        if matches!(spec.action, Action::Help { .. } | Action::Away { .. }) {
            pages.push(spec.name.clone());
        }
    }
    let font = cfg.theme.map(|t| Font::load(game, t)).transpose()?;
    let mut books = BTreeMap::new();
    for spec in &cfg.change {
        let Action::Help { book: files, .. } = &spec.action else { continue };
        if files.is_empty() {
            continue;
        }
        let book = Book::load(game, files, &mut fields).map_err(|e| format!("{}: {e}", spec.name))?;
        font.iter().try_for_each(|font| book.fits(font)).map_err(|e| format!("{}: {e}", spec.name))?;
        books.insert(spec.name.clone(), book);
    }
    cfg.change.iter().try_for_each(|spec| spec.validate(&fields).map_err(|e| format!("{}: {e}", spec.name)))?;
    if let Some(font) = &font {
        let titles = cfg.change.iter().filter_map(|spec| match &spec.action {
            Action::Help { title, .. } => Some((&spec.name, title)),
            _ => None,
        });
        let says = cfg.change.iter().filter_map(|spec| match &spec.action {
            Action::Axes { sets, .. } => Some(sets.iter().filter_map(|set| Some((&spec.name, set.say.as_ref()?)))),
            _ => None,
        });
        let holds = cfg.change.iter().filter_map(|spec| match &spec.action {
            Action::Keys { also, .. } => Some(also.iter().filter_map(|more| Some((&spec.name, &more.hold.as_ref()?.say)))),
            _ => None,
        });
        let acts = cfg.change.iter().filter_map(|spec| match &spec.action {
            Action::Point { acts, .. } => Some(acts.iter().filter_map(|act| Some((&spec.name, act.say.as_ref()?)))),
            _ => None,
        });
        for (name, text) in titles.chain(says.flatten()).chain(acts.flatten()).chain(holds.flatten()).chain(help.iter().map(|line| (&line.change, &line.text))) {
            text.lines().try_for_each(|line| font.fits(line)).map_err(|e| format!("{name}: {e}"))?;
        }
        for spec in &cfg.change {
            let Action::Notes { notes } = &spec.action else { continue };
            notes.iter().try_for_each(|note| font.fits(&fields.widest(&note.say))).map_err(|e| format!("{}: {e}", spec.name))?;
        }
    }
    let here = books.values_mut().flat_map(|book| std::mem::take(&mut book.here)).collect();
    let ways: Vec<_> = books.values_mut().flat_map(|book| std::mem::take(&mut book.ways)).collect();
    let charts = cfg.change.iter().filter_map(|spec| {
        let (Action::Marks(marks), Some(font)) = (&spec.action, &font) else { return None };
        let cell = (font.theme.advance, font.theme.letter[1]);
        Some(Chart { change: spec.name.clone(), when: spec.when.clone(), unless: spec.unless.clone(), marks: marks.clone(), ways: ways.clone(), cell })
    });
    let charts = charts.collect();
    let menus = cfg.change.iter().filter(|spec| matches!(&spec.action, Action::Point { click: Some(_), .. })).map(|spec| (spec.name.clone(), spec.when.clone())).collect();
    let shared = Rc::new(Shared { fields, here, charts, flags, down: Default::default(), help, pages, font, typing: cfg.typing, typed: Default::default(), menus, aside: Default::default(), said: Default::default() });
    cfg.change.sort_by_key(|s| matches!(s.action, Action::Help { .. }));
    let mut changes = Offered::new();
    for spec in cfg.change {
        let art = match &spec.action {
            Action::Picture { original, replacement, tolerance, misses } => {
                Some(Art::load(game, original, replacement, *tolerance, *misses)?)
            }
            Action::Panel { .. } | Action::Marks(_) | Action::Notes { .. } | Action::Guide(_) | Action::Help { .. } | Action::Away { .. } if shared.font.is_none() => {
                return Err("supply [theme] to draw text".into())
            }
            Action::Pace { say, .. } if shared.font.is_none() && !say.is_empty() => {
                return Err("supply [theme] to draw text".into())
            }
            Action::Point { acts, .. } if shared.font.is_none() && acts.iter().any(|act| act.say.is_some()) => {
                return Err("supply [theme] to draw text".into())
            }
            Action::Keys { also, .. } if shared.font.is_none() && also.iter().any(|more| more.hold.is_some()) => {
                return Err("supply [theme] to draw text".into())
            }
            Action::Steer { stopped_by: Some(id), .. } if !shared.flags.contains_key(id) => {
                return Err(format!("unknown stop switch {id}"))
            }
            Action::Axes { axis, sets, .. } => {
                let with = |axis: &config::Axis| [axis.home.as_ref().and_then(|home| home.with.clone()), axis.mouse.as_ref().map(|mouse| mouse.with.clone())];
                if let Some(id) = axis.iter().chain(sets.iter().flat_map(|set| &set.axis)).flat_map(with).flatten().find(|id| !shared.flags.contains_key(id)) {
                    return Err(format!("unknown switch {id}"));
                }
                if shared.font.is_none() && sets.iter().any(|set| set.say.is_some()) {
                    return Err("supply [theme] to draw text".into());
                }
                None
            }
            _ => None,
        };
        let on = spec.on;
        let book = books.remove(&spec.name);
        changes.push((
            match spec.action {
                Action::Notes { .. } => Box::new(notes::Notes::new(spec, shared.clone())),
                Action::Guide(_) => Box::new(guide::Guiding::new(spec, shared.clone(), ways.clone())),
                Action::Reticle { center } => Box::new(reticle::Reticle::new(spec, shared.clone(), center)),
                Action::Pace { .. } => Box::new(pace::Pace::new(spec, shared.clone())),
                Action::Axes { .. } => Box::new(axes::Axes::new(spec, shared.clone())),
                _ => Box::new(Control::new(spec, shared.clone(), art, book)),
            },
            on,
        ));
    }
    Ok(changes)
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    let mut cfg = parse(&source(game)?)?;
    let trail = cfg.chart.take().map(|spec| Trail::new(game, spec, Fields::load(game, &cfg.fields)?)).transpose()?;
    let mut offered = build(game, cfg)?;
    offered.extend(trail.map(|trail| (Box::new(trail) as Box<dyn Change>, true)));
    Ok(offered)
}

pub fn chart(s: &Session) -> Option<&::chart::Chart> {
    s.onlooker::<Trail>().map(Trail::chart)
}

#[derive(Default)]
pub struct Held {
    pub pause: bool,
    pub note: bool,
    pub menu: bool,
    pub steps: Vec<Option<String>>,
    pub words: Option<String>,
}

pub fn held(s: &Session) -> Held {
    let mut held = Held::default();
    for (name, on) in s.switches() {
        if let Some(control) = s.change::<Control>(&name) {
            control.tell(on, &mut held);
            if held.words.is_none() {
                held.words = control.shared.words();
            }
        } else if let Some(pace) = s.change::<pace::Pace>(&name) {
            held.steps.push(pace.step());
        }
    }
    held
}

pub fn aside(s: &Session) {
    s.switches().iter().filter_map(|(name, _)| s.change::<Control>(name)).for_each(|control| control.shared.aside.set(true));
}

fn times(by: f64) -> String {
    format!("Speed x{}", (by * 100.).round() / 100.)
}

pub struct Where {
    fields: Fields,
    here: Vec<Here>,
}

impl Where {
    pub fn read(game: &Game) -> Result<Self, String> {
        let cfg = parse(&source(game)?)?;
        let mut fields = Fields::load(game, &cfg.fields)?;
        let files = cfg.change.iter().filter_map(|spec| match &spec.action {
            Action::Help { book, .. } if !book.is_empty() => Some(book),
            _ => None,
        });
        let books = files.map(|files| Book::load(game, files, &mut fields)).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { fields, here: books.into_iter().flat_map(|book| book.here).collect() })
    }

    pub fn here(&self, world: &World) -> Option<(String, String)> {
        whereabouts(&self.here, &self.fields, world)
    }
}

fn bytes(words: &str) -> Result<Item, String> {
    let mut list = Array::new();
    for word in words.split(',') {
        let n = decimal(word)?;
        if n > u8::MAX as u32 {
            return Err(format!("byte out of range {word}, use comma-separated bytes"));
        }
        list.push(n as i64);
    }
    Ok(value(list))
}

fn run(args: &[String]) -> Result<(), String> {
    let game = Game::open(&args[1])?;
    let text = source(&game)?;
    let cmd: Vec<_> = args[2..].iter().map(String::as_str).collect();
    let mut doc = text.parse::<Document>().map_err(|e| e.to_string())?;
    match cmd.as_slice() {
        [] | ["list"] => {
            let cfg = parse(&text)?;
            for spec in &cfg.change {
                println!("{}\t{}\t{}", spec.name, if spec.on { "on" } else { "off" }, spec.help_line().unwrap_or_default());
            }
            return Ok(());
        }
        ["bench", ..] => return bench::run(&game, &args[3..], parse(&text)?),
        [setting @ ("on" | "off"), name] => {
            let table = doc
                .get_mut("change")
                .and_then(Item::as_array_of_tables_mut)
                .and_then(|all| all.iter_mut().find(|t| t.get("name").and_then(Item::as_str) == Some(*name)))
                .ok_or_else(|| format!("unknown change {name}"))?;
            table["on"] = value(*setting == "on");
        }
        ["add", kind, name, rest @ ..] => {
            let mut entry = Table::new();
            entry["name"] = value(*name);
            entry["kind"] = value(*kind);
            match (*kind, rest) {
                ("key", [from, to]) => {
                    entry["key"] = value(*from);
                    entry["to"] = value(*to);
                }
                ("number", [place, old, new]) => {
                    entry["place"] = value(*place);
                    entry["old"] = bytes(old)?;
                    entry["new"] = bytes(new)?;
                }
                _ => return Err(USAGE.into()),
            }
            if !doc.contains_key("change") {
                doc["change"] = Item::ArrayOfTables(ArrayOfTables::new());
            }
            doc["change"].as_array_of_tables_mut().ok_or("use [[change]]")?.push(entry);
        }
        _ => return Err(USAGE.into()),
    }
    let out = doc.to_string();
    build(&game, parse(&out)?)?;
    write(&game.path(FILE), out.as_bytes())?;
    println!("saved {}", game.path(FILE).display());
    Ok(())
}

pub fn command(args: &[String]) -> i32 {
    if args.len() < 2 || args[1] == "--help" {
        println!("{USAGE}");
        return if args.len() < 2 { 2 } else { 0 };
    }
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("change: {e}");
            if e == USAGE {
                2
            } else {
                1
            }
        }
    }
}
