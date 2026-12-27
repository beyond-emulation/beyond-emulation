mod axes;
mod bench;
pub mod cheats;
mod config;
mod controls;
mod fields;
mod named;
mod pace;
mod paint;
mod reticle;

use config::{Action, Config};
use controls::{Control, Flags, Line, Shared};
use fields::{decimal, Fields};
use game::{read, write, Game, Offered};
pub use named::{describe, read_name};
use paint::{Art, Font};
pub use paint::read_art;
use std::collections::BTreeMap;
use std::rc::Rc;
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
        spec.validate(&fields).map_err(|e| format!("{}: {e}", spec.name))?;
        help.extend(spec.help_lines().into_iter().map(|(when, text)| Line { change: spec.name.clone(), when, text }));
        if matches!(spec.action, Action::Help { .. }) {
            pages.push(spec.name.clone());
        }
    }
    let font = cfg.theme.map(|t| Font::load(game, t)).transpose()?;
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
        for (name, text) in titles.chain(says.flatten()).chain(holds.flatten()).chain(help.iter().map(|line| (&line.change, &line.text))) {
            text.lines().try_for_each(|line| font.fits(line)).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    let shared = Rc::new(Shared { fields, flags, down: Default::default(), help, pages, font, typing: cfg.typing, typed: Default::default() });
    cfg.change.sort_by_key(|s| matches!(s.action, Action::Help { .. }));
    let mut changes = Offered::new();
    for spec in cfg.change {
        let art = match &spec.action {
            Action::Picture { original, replacement, tolerance, misses } => {
                Some(Art::load(game, original, replacement, *tolerance, *misses)?)
            }
            Action::Panel { .. } | Action::Help { .. } | Action::Pace { .. } if shared.font.is_none() => {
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
        changes.push((
            match spec.action {
                Action::Reticle { center } => Box::new(reticle::Reticle::new(spec, shared.clone(), center)),
                Action::Pace { .. } => Box::new(pace::Pace::new(spec, shared.clone())),
                Action::Axes { .. } => Box::new(axes::Axes::new(spec, shared.clone())),
                _ => Box::new(Control::new(spec, shared.clone(), art)),
            },
            on,
        ));
    }
    Ok(changes)
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    build(game, parse(&source(game)?)?)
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
