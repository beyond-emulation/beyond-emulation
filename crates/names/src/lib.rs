mod carry;
mod compare;
mod discover;
mod scenes;
mod survey;

use game::{Game, Offered};
use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};
use machine::RAM;
use serde::{Deserialize, Serialize};
use session::{Moment, Picture, Place, Session, Step};
use std::collections::BTreeMap;
use toml::{Table, Value};

type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize)]
struct Config {
    sheet: String,
    person: String,
    item: String,
    ms: u64,
    profile: String,
    lists: BTreeMap<String, Interest>,
    fields: BTreeMap<String, [usize; 4]>,
}

#[derive(Deserialize)]
struct Interest {
    show: String,
    select: String,
    mode: String,
    letters: String,
    patch: [usize; 4],
    #[serde(default)]
    labels: Vec<String>,
    rank_grid: Option<[usize; 3]>,
    #[serde(default)]
    terminator: String,
    #[serde(default)]
    price: String,
    #[serde(default)]
    price_patch: [usize; 4],
}

#[derive(Serialize, Deserialize)]
struct Object {
    first: String,
    apart: usize,
    count: usize,
}

impl Object {
    fn at(&self, n: usize) -> Result<Place> {
        Ok(self.first.parse::<Place>()?.after((n * self.apart) as u32))
    }
}

#[derive(Serialize, Deserialize)]
struct Proof {
    place: String,
    width: usize,
    before: String,
    predicted: String,
    changed: usize,
    patch: [usize; 4],
    control: String,
    control_pixels: usize,
    moment: String,
    key: String,
}

#[derive(Serialize, Deserialize)]
struct List {
    first: String,
    bytes: usize,
    count: usize,
    walk: String,
    limit: String,
    loop_start: String,
    observed: Vec<String>,
    evidence: Proof,
}

#[derive(Serialize, Deserialize)]
struct Schema {
    letters: String,
    reader: String,
    people: Object,
    items: Object,
    fields: BTreeMap<String, Proof>,
    lists: BTreeMap<String, List>,
}

fn data(game: &Game, path: &str) -> Result<Table> {
    game.data(path)?.ok_or_else(|| format!("missing {path}"))
}

fn text<'a>(q: &'a Table, name: &str) -> Result<&'a str> {
    q.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("expected {name}"))
}

fn section<'a>(q: &'a Table, name: &str) -> Result<&'a Table> {
    q.get(name)
        .and_then(Value::as_table)
        .ok_or_else(|| format!("missing [{name}]"))
}

fn config(values: &Table) -> Result<Config> {
    section(values, "discovery")?
        .clone()
        .try_into()
        .map_err(|e| format!("discovery: {e}"))
}

fn put(game: &Game, file: &str, data: &impl Serialize) -> Result<()> {
    let body = toml::to_string_pretty(data).map_err(|e| e.to_string())?;
    game::write(&game.path(file), body.as_bytes())
}

fn at(s: &Session, place: &Place) -> Result<usize> {
    s.parts()
        .linear(place)
        .map(|v| v as usize)
        .ok_or_else(|| format!("{place} is not loaded"))
}

fn bytes<'a>(s: &'a Session, place: &Place, len: usize) -> Result<&'a [u8]> {
    let start = at(s, place)?;
    s.machine
        .memory(RAM)
        .get(start..start + len)
        .ok_or_else(|| format!("{place} outside memory"))
}

fn word(s: &Session, place: &Place) -> Result<u16> {
    let p = bytes(s, place, 2)?;
    Ok(u16::from_le_bytes([p[0], p[1]]))
}

fn image<'a>(s: &'a Session, part: &str) -> Result<&'a [u8]> {
    let n = s
        .parts()
        .known()
        .iter()
        .find(|p| p.name == part)
        .ok_or("no image")?
        .image;
    bytes(s, &Place::new(part, 0), n)
}

fn decode(code: &[u8], i: usize) -> Instruction {
    Decoder::with_ip(16, &code[i..], i as u64, DecoderOptions::NONE).decode()
}

fn access(s: &Session, pc: &Place) -> Result<Place> {
    let ins = decode(bytes(s, pc, 15)?, 0);
    let r = s.registers();
    let n = ins
        .virtual_address(
            if ins.op0_kind() == OpKind::Memory {
                0
            } else {
                1
            },
            0,
            |reg, _, _| find::reg(&r, reg),
        )
        .ok_or("no operand")?;
    s.parts()
        .place_of(n as u32)
        .ok_or_else(|| format!("outside a part at {pc}"))
}

fn type_key(s: &mut Session, key: &str) -> Result<()> {
    let k = session::typed_key(key).ok_or_else(|| format!("unknown key {key}"))?;
    if !s.type_key(k) {
        return Err(format!("key refused: {key}"));
    }
    Ok(())
}

fn find_all(bytes: &[u8], pattern: &[u8]) -> Vec<usize> {
    bytes
        .windows(pattern.len())
        .enumerate()
        .filter(|(_, v)| v.eq_ignore_ascii_case(pattern))
        .map(|(i, _)| i)
        .collect()
}

fn describe(game: &Game, moment: &str) -> Result<()> {
    let mut s = game.load_with(&game.moment(moment)?, &bare())?;
    let line = layer::describe(game, &mut s)?.ok_or("no description available")?;
    game::write(
        &game.moment_file(moment).with_extension("txt"),
        line.as_bytes(),
    )?;
    println!("{moment}: {line}");
    Ok(())
}

fn bare() -> game::With<'static> {
    game::With {
        bare: true,
        ..Default::default()
    }
}

fn execute(args: &[String]) -> Result<()> {
    let usage = "port names GAME [describe MOMENT | compare | carried [PLAY...]]";
    let [cmd, name, opts @ ..] = args else {
        return Err(usage.into());
    };
    if cmd != "names" {
        return Err("only read-only names are supported".into());
    }
    let game = Game::open(name)?;
    match opts {
        [verb] if verb == "compare" => compare::run(&game),
        [verb, plays @ ..] if verb == "carried" => carry::run(&game, plays),
        [verb, moment] if verb == "describe" => describe(&game, moment),
        [] => {
            let values = data(&game, "values.toml")?;
            let schema = if values.contains_key("discovery") {
                discover::run(&game, &values, &config(&values)?)?;
                data(&game, "names.toml")?
            } else {
                Table::new()
            };
            survey::run(&game, &values, schema)
        }
        _ => Err(usage.into()),
    }
}

pub fn command(args: &[String]) -> i32 {
    match execute(args) {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("port: {why}");
            1
        }
    }
}

pub fn changes(_: &Game) -> Result<Offered> {
    Ok(Vec::new())
}
