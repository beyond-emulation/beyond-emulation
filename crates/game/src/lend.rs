use crate::folder::{Game, Offered};
use crate::script;
use session::{hex_bytes, Index, Lend, List, Lists, Number, Place, Rule, Shift, Table};
use toml::Value;

pub const LEND_FILE: &str = "lend.toml";
const CHANGE: [&str; 5] = ["on", "numbers", "tables", "lists", "jumps"];
const TABLE: [&str; 9] = ["first", "bytes", "old", "lent", "room", "rules", "records", "apart", "saved"];
const RULE: [&str; 4] = ["at", "address", "back", "entry"];
const LIST: [&str; 8] = ["name", "start", "places", "cleared", "bytes", "old", "lent", "room"];
const JUMP: [&str; 3] = ["at", "from", "less"];

type Told = toml::Table;

fn only(told: &Told, known: &[&str]) -> Result<(), String> {
    match told.keys().find(|key| !known.contains(&key.as_str())) {
        Some(unknown) => Err(format!("{unknown} is not known; known are {}", known.join(", "))),
        None => Ok(()),
    }
}

fn text<'a>(told: &'a Told, key: &str) -> Result<&'a str, String> {
    told.get(key).ok_or(format!("{key} is missing"))?.as_str().ok_or(format!("{key} is no text"))
}

fn count(told: &Told, key: &str) -> Result<usize, String> {
    let number = told.get(key).ok_or(format!("{key} is missing"))?.as_integer();
    number.and_then(|number| usize::try_from(number).ok()).filter(|number| *number > 0).ok_or(format!("{key} is no number above 0"))
}

fn place(told: &Told, key: &str) -> Result<Option<Place>, String> {
    told.get(key).map(|_| text(told, key)?.parse()).transpose()
}

fn list<'a>(told: &'a Told, key: &str) -> Result<&'a [Value], String> {
    told.get(key).map_or(Ok(&[]), |value| value.as_array().map(Vec::as_slice).ok_or(format!("{key} is no list")))
}

fn number(value: &Value) -> Result<Number, String> {
    let words: Vec<&str> = value.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let [place, old, new] = words[..] else { return Err("a number is [place, bytes there, new bytes]".to_string()) };
    let number = Number { place: place.parse()?, old: hex_bytes(old)?, new: hex_bytes(new)? };
    if number.old.len() == number.new.len() { Ok(number) } else { Err(format!("the number at {place} would change its length")) }
}

fn rule(value: &Value) -> Result<Rule, String> {
    let told = value.as_table().ok_or("a rule is { at, address, back }")?;
    only(told, &RULE)?;
    let entry = told.get("entry").map(|_| text(told, "entry")?.parse()).transpose()?;
    Ok(Rule { at: text(told, "at")?.parse()?, address: text(told, "address")?.parse()?, back: place(told, "back")?, entry })
}

fn entries(told: &Told, bytes: usize) -> Result<Vec<Vec<u8>>, String> {
    let lent = match told.get("lent") {
        Some(Value::Array(_)) => list(told, "lent")?.iter().map(|entry| hex_bytes(entry.as_str().unwrap_or_default())).collect::<Result<_, _>>()?,
        _ => vec![Vec::new(); count(told, "lent")?],
    };
    if let Some(long) = lent.iter().position(|entry: &Vec<u8>| entry.len() > bytes) {
        return Err(format!("entry {} of lent is longer than {bytes} bytes", long + 1));
    }
    Ok(lent)
}

fn texts(told: &Told) -> Result<Vec<Vec<u8>>, String> {
    let one = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(|text| text.as_bytes().to_vec());
    list(told, "lent")?.iter().map(one).collect::<Option<Vec<_>>>().filter(|texts| !texts.is_empty()).ok_or("a table without bytes is one of texts: lent holds them with their end mark".to_string())
}

fn table(value: &Value) -> Result<Table, String> {
    let told = value.as_table().ok_or("tables is no list of tables")?;
    only(told, &TABLE)?;
    let (bytes, old) = (if told.contains_key("bytes") { count(told, "bytes")? } else { 0 }, count(told, "old")?);
    let lent = if bytes == 0 { texts(told)? } else { entries(told, bytes)? };
    let rules: Vec<Rule> = list(told, "rules")?.iter().map(rule).collect::<Result<_, _>>()?;
    if bytes == 0 && rules.iter().any(|rule| rule.entry.is_none()) {
        return Err("a rule of a table of texts needs entry: where the number of the text lies".to_string());
    }
    let (records, apart) = if told.contains_key("records") { (count(told, "records")?, count(told, "apart")?) } else { (1, 0) };
    let room = place(told, "room")?;
    let saved = told.get("saved").map_or(Some(false), Value::as_bool).ok_or("saved is neither true nor false")?;
    if saved && room.is_none() {
        return Err("saved needs room: free bytes which the game itself saves and loads".to_string());
    }
    if records > 1 && apart < (old + lent.len()) * bytes {
        return Err("the records lie closer together than the list with its lent entries is long".to_string());
    }
    Ok(Table { first: text(told, "first")?.parse()?, bytes, old, lent, room, rules, records, apart, saved })
}

fn places(told: &Told, key: &str) -> Result<Vec<Place>, String> {
    list(told, key)?.iter().map(|value| value.as_str().ok_or(format!("{key} holds something that is no place"))?.parse()).collect()
}

fn script_list(value: &Value) -> Result<List, String> {
    let told = value.as_table().ok_or("lists is no list of tables")?;
    only(told, &LIST)?;
    let (name, bytes) = (text(told, "name")?.to_string(), count(told, "bytes")?);
    let start = told.get("start").map(|_| text(told, "start")?.parse()).transpose()?;
    let room = place(told, "room")?.ok_or(format!("{name}: room is missing: a free spot within reach of the script machine"))?;
    Ok(List { name, start, places: places(told, "places")?, cleared: places(told, "cleared")?, bytes, old: count(told, "old")?, lent: entries(told, bytes)?, room })
}

fn shift(value: &Value) -> Result<Shift, String> {
    let told = value.as_table().ok_or("a jump is { at, from }")?;
    only(told, &JUMP)?;
    let small = |key: &str| count(told, key).and_then(|number| u16::try_from(number).map_err(|_| format!("{key} is too large")));
    Ok(Shift { at: text(told, "at")?.parse()?, from: small("from")?, less: if told.contains_key("less") { small("less")? } else { 1 } })
}

fn change(name: &str, value: &Value, index: Option<&Index>) -> Result<(Lend, bool), String> {
    let told = value.as_table().ok_or("it is no table")?;
    only(told, &CHANGE)?;
    let on = told.get("on").map_or(Some(true), Value::as_bool).ok_or("on is neither true nor false")?;
    let numbers = list(told, "numbers")?.iter().map(number).collect::<Result<_, _>>()?;
    let tables = list(told, "tables")?.iter().map(table).collect::<Result<_, _>>()?;
    let lists: Vec<List> = list(told, "lists")?.iter().map(script_list).collect::<Result<_, _>>()?;
    let shifts: Vec<Shift> = list(told, "jumps")?.iter().map(shift).collect::<Result<_, _>>()?;
    let lend = Lend::new(name, numbers, tables);
    if lists.is_empty() && shifts.is_empty() {
        return Ok((lend, on));
    }
    let index = index.ok_or("lists and jumps need [script] with its index in game.toml")?;
    Ok((lend.with_lists(Lists::new(index.clone(), lists, shifts)), on))
}

fn index(game: &Game) -> Result<Option<Index>, String> {
    let Some(told) = game.told.get("script").and_then(Value::as_table) else { return Ok(None) };
    Ok(script::interpreter(told, Vec::new())?.index)
}

pub fn lent(game: &Game) -> Result<Offered, String> {
    let mut offered: Offered = Vec::new();
    let index = index(game)?;
    for (name, value) in game.data(LEND_FILE)?.iter().flatten() {
        let (lend, on) = change(name, value, index.as_ref()).map_err(|why| format!("{}, {name}: {why}", game.path(LEND_FILE).display()))?;
        offered.push((Box::new(lend), on));
    }
    Ok(offered)
}

pub struct Fault {
    pub told: String,
    name: String,
    value: Value,
}

fn rows(told: &Told, key: &str) -> usize {
    told.get(key).and_then(Value::as_array).map_or(0, Vec::len)
}

fn row<'a>(told: &'a mut Told, key: &str, at: usize) -> Option<&'a mut Told> {
    told.get_mut(key)?.as_array_mut()?.get_mut(at)?.as_table_mut()
}

fn drop_row(told: &mut Told, key: &str, at: usize) -> Option<Value> {
    Some(told.get_mut(key)?.as_array_mut()?.remove(at))
}

fn shown(value: Option<Value>) -> String {
    match value {
        Some(Value::String(text)) => text,
        Some(Value::Array(all)) => shown(all.into_iter().next()),
        Some(Value::Table(told)) => shown(told.get("at").or(told.get("name")).cloned()),
        _ => String::new(),
    }
}

fn spoil(told: &mut Told) -> Option<String> {
    let is_text = !told.contains_key("bytes");
    let first = told.get_mut("lent")?.as_array_mut()?.first_mut()?;
    if is_text {
        let was = first.as_str()?.to_string();
        let spoilt: String = was.chars().take(1).map(|letter| (letter as u8 ^ 1) as char).chain(was.chars().skip(1)).collect();
        *first = Value::String(spoilt.clone());
        return Some(format!("entry {was} made {spoilt}"));
    }
    let mut bytes = hex_bytes(first.as_str()?).ok()?;
    bytes[0] ^= 1;
    let spoilt: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    let was = std::mem::replace(first, Value::String(spoilt.join(" ")));
    Some(format!("entry {} made {}", shown(Some(was)), spoilt.join(" ")))
}

pub fn faults(game: &Game, file: &str, name: &str) -> Result<Vec<Fault>, String> {
    let told = game.data(file)?.and_then(|all| all.get(name)?.as_table().cloned()).ok_or(format!("{} has no {name}", game.path(file).display()))?;
    let mut faults = Vec::new();
    let mut plant = |act: &dyn Fn(&mut Told) -> Option<String>| {
        let mut told = told.clone();
        if let Some(what) = act(&mut told) {
            faults.push(Fault { told: what, name: name.to_string(), value: Value::Table(told) });
        }
    };
    for at in 0..rows(&told, "numbers") {
        plant(&|told| Some(format!("number {} left out", shown(drop_row(told, "numbers", at)))));
    }
    for table in 0..rows(&told, "tables") {
        let rules = told["tables"][table].as_table().map_or(0, |table| rows(table, "rules"));
        for rule in 0..rules {
            plant(&|told| Some(format!("rule {} left out", shown(drop_row(row(told, "tables", table)?, "rules", rule)))));
            plant(&|told| Some(format!("way back {} left out", shown(Some(row(row(told, "tables", table)?, "rules", rule)?.remove("back")?)))));
        }
        plant(&|told| spoil(row(told, "tables", table)?));
    }
    for list in 0..rows(&told, "lists") {
        plant(&|told| {
            let list = row(told, "lists", list)?;
            let ways = [list.remove("start"), list.remove("places")];
            ways.iter().any(Option::is_some).then(|| format!("list {} left out", shown(list.get("name").cloned())))
        });
        plant(&|told| {
            let list = row(told, "lists", list)?;
            list.remove("cleared").map(|_| format!("clearing of {} left out", shown(list.get("name").cloned())))
        });
        plant(&|told| spoil(row(told, "lists", list)?));
    }
    for at in 0..rows(&told, "jumps") {
        plant(&|told| Some(format!("jump {} left out", shown(drop_row(told, "jumps", at)))));
    }
    Ok(faults)
}

pub fn lend(game: &Game, file: &str, name: &str, fault: Option<&Fault>) -> Result<Lend, String> {
    let all = game.data(file)?.unwrap_or_default();
    let value = match fault {
        Some(fault) if fault.name == name => &fault.value,
        _ => all.get(name).ok_or(format!("{} has no {name}", game.path(file).display()))?,
    };
    Ok(change(name, value, index(game)?.as_ref())?.0)
}
