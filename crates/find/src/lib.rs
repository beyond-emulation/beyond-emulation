mod kind;
mod pcode;
mod screen;
mod sizes;
mod trace;
mod value;

use game::{Game, With};
use session::{Halt, Script, Session};
use std::path::{Path, PathBuf};
use toml::{Table, Value};

type Result<T> = std::result::Result<T, String>;

const HELP: &str = "port find GAME value|uses|screen|kind|sizes [NAME]
  --from MOMENT  --save MOMENT  --replace DOSFILE=PATH  --keys PATH  --ms MS
  --part PART  --place PART+HEX  --width BYTES  --before N  --expect N  --value NAME
  --count N  --file FILE  --bits BITS  --start NAME  --font NAME  --shot
Searches live in [search.NAME] in values.toml or sizes.toml.
Use --prepare to stop after setup. See crates/find/README.md for the input formats.";

fn string<'a>(table: &'a Table, key: &str) -> &'a str {
    table.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn num(table: &Table, key: &str) -> Option<usize> {
    table.get(key)?.as_integer()?.try_into().ok()
}

fn strings<'a>(table: &'a Table, key: &str) -> impl Iterator<Item = &'a str> {
    table
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn section<'a>(table: &'a Table, group: &str, name: &str) -> Option<&'a Table> {
    table.get(group)?.get(name)?.as_table()
}

fn record(table: &mut Table, group: &str, name: &str, fields: Table) -> Result<()> {
    table
        .entry(group)
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| format!("{group} must be a table"))?
        .insert(name.to_owned(), Value::Table(fields));
    Ok(())
}

fn duration(q: &Table) -> Result<u64> {
    num(q, "ms").map(|n| n as u64).ok_or_else(|| "supply ms for the recording".into())
}

fn play(s: &mut Session, text: &str, ms: Option<u64>) -> Result<()> {
    let mut keys = Script::new(text)?;
    let start = s.clock();
    let limit = ms.unwrap_or(180_000);
    while s.clock() - start < limit {
        if ms.is_none() && keys.done(s) {
            return Ok(());
        }
        match s.play(&mut keys, None, Some(limit - (s.clock() - start)))? {
            Halt::Mark(_) => continue,
            _ => break,
        }
    }
    if ms.is_none() && !keys.done(s) {
        return Err("setup timed out".into());
    }
    Ok(())
}

fn read_table(path: &Path) -> Result<Table> {
    if !path.exists() {
        return Ok(Table::new());
    }
    let text = String::from_utf8(game::read(path)?).map_err(|e| e.to_string())?;
    text.parse().map_err(|e| format!("{}: {e}", path.display()))
}

struct Request {
    game: String,
    verb: String,
    name: String,
    options: Table,
    shot: bool,
    prepare: bool,
}

fn parse(args: &[String]) -> Result<Request> {
    let [_, first, second, rest @ ..] = args else {
        return Err(HELP.into());
    };
    let verbs = ["value", "sizes", "uses", "kind", "screen"];
    let (game, verb) = if verbs.contains(&first.as_str()) {
        (second, first)
    } else {
        (first, second)
    };
    if !verbs.contains(&verb.as_str()) {
        return Err(HELP.into());
    }
    let mut words = rest.iter().peekable();
    let name = if words.peek().is_some_and(|s| !s.starts_with("--")) {
        words.next().unwrap()
    } else {
        verb
    };
    let mut req = Request {
        game: game.clone(),
        verb: verb.clone(),
        name: name.clone(),
        options: Table::new(),
        shot: false,
        prepare: false,
    };
    while let Some(flag) = words.next() {
        match flag.as_str() {
            "--shot" => {
                req.shot = true;
                continue;
            }
            "--prepare" => {
                req.prepare = true;
                continue;
            }
            _ => {}
        }
        let next = words.next().ok_or_else(|| format!("{flag} needs an argument"))?;
        let key = flag.trim_start_matches("--");
        let value = match key {
            "ms" | "width" | "count" | "before" | "expect" | "bits" => {
                Value::Integer(next.parse().map_err(|_| format!("bad number {next}"))?)
            }
            "keys" => Value::String(String::from_utf8(game::read(Path::new(next))?).map_err(|e| e.to_string())?),
            "from" | "save" | "replace" | "part" | "place" | "file" | "start" | "value" | "font" => Value::String(next.clone()),
            _ => return Err(format!("unknown option {flag}")),
        };
        req.options.insert(key.into(), value);
    }
    Ok(req)
}

pub fn boot(game: &Game, q: &Table) -> Result<Session> {
    let mut with = With {
        bare: true,
        how: string(q, "start"),
        ..With::default()
    };
    let s = if let Some(from) = q.get("from").and_then(Value::as_str) {
        game.load_with(&game.moment(from)?, &with)?
    } else {
        if let Some(t) = q.get("replace").and_then(Value::as_str) {
            let (dos, path) = t.split_once('=').ok_or("use --replace DOSFILE=PATH")?;
            with.changed.push((dos.to_owned(), game::read(Path::new(path))?));
        }
        let mut s = game.start_with(&with)?;
        s.run_up(60_000)?;
        play(&mut s, string(q, "setup"), None)?;
        s
    };
    if let Some(save) = q.get("save").and_then(Value::as_str) {
        game.keep(save, &s.save()?)?;
        println!("saved {} at {} ms", game.moment_file(save).display(), s.clock());
    }
    Ok(s)
}

fn execute(req: Request) -> Result<()> {
    let folder = if Path::new(&req.game).is_dir() {
        PathBuf::from(&req.game)
    } else {
        game::games()?.join(&req.game)
    };
    let path = folder.join(if req.verb == "sizes" { "sizes.toml" } else { "values.toml" });
    let mut data = read_table(&path)?;
    let name = &req.name;
    let mut q = section(&data, "search", name).cloned().unwrap_or_default();
    q.extend(req.options);
    if req.verb == "sizes" || req.verb == "kind" {
        let files = if folder.join("game.toml").exists() {
            Game::open(&req.game)?.files
        } else {
            game::store().join("games").join(folder.file_name().ok_or("missing game folder")?)
        };
        let out = if req.verb == "sizes" {
            sizes::find(&files, &q)?
        } else {
            kind::find(&files, &q)?
        };
        record(&mut data, "result", name, out)?;
    } else {
        let game = Game::open(&req.game)?;
        let mut s = boot(&game, &q)?;
        if !req.prepare {
            let result = match req.verb.as_str() {
                "value" if q.contains_key("labels") => trace::labels(&mut s, &q, name, &mut data),
                "value" => value::find(&mut s, &q, name, &mut data, req.shot.then_some(game.out.as_path())),
                "uses" => trace::uses(&mut s, &q, name, &mut data),
                "screen" => play(&mut s, string(&q, "keys"), Some(num(&q, "ms").unwrap_or(0) as u64)),
                _ => unreachable!(),
            };
            if req.shot {
                screen::shot(&s.dots(), &game.out.join(format!("{name}.png")))?
            }
            result?;
            if req.verb == "screen" || (req.verb == "value" && q.contains_key("font")) {
                screen::scan(&s.dots(), &q, name, &mut data)?;
            }
        } else {
            if req.shot {
                screen::shot(&s.dots(), &game.out.join(format!("{name}.png")))?
            }
            return Ok(());
        }
    }
    game::write(&path, data.to_string().as_bytes())?;
    println!("wrote {}", path.display());
    Ok(())
}

pub fn command(args: &[String]) -> i32 {
    if args.iter().any(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return 0;
    }
    let req = match parse(args) {
        Ok(req) => req,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    match execute(req) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("find: {e}");
            1
        }
    }
}
pub use screen::{words, Word};
pub use trace::{labels, reg, series};
