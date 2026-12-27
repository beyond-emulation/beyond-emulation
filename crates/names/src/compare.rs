use super::*;
use crate::survey::crop;
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct Plan {
    panel: String,
    compare: Vec<Stops>,
    #[serde(default)]
    digits: Vec<String>,
}

#[derive(Deserialize)]
struct Stops {
    moments: Vec<String>,
    #[serde(default)]
    views: Vec<View>,
    #[serde(default)]
    pixels: Vec<Patch>,
}

#[derive(Deserialize)]
struct View {
    key: String,
    ms: u64,
    words: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Patch {
    field: String,
    rect: [usize; 4],
    #[serde(default)]
    samples: BTreeMap<String, String>,
}

fn digits(mask: &[String], pic: &Picture, [x, y, w, h]: [usize; 4]) -> Result<String> {
    if mask.len() != 10 || h == 0 || w == 0 || w % h != 0 || h > 8 {
        return Err("invalid digit samples".into());
    }
    let mut line = String::new();
    for pos in (x..x + w).step_by(h) {
        let pixels = crop(pic, [pos, y, h, h])?;
        let rows = pixels
            .chunks_exact(h)
            .map(|row| {
                row.iter()
                    .fold(0u8, |n, p| (n << 1) | u8::from(p & 0xffffff == 0))
            })
            .collect::<Vec<_>>();
        if rows.iter().all(|b| *b == 0) && line.is_empty() {
            continue;
        }
        let bits = rows.iter().map(|n| format!("{n:02X}")).collect::<String>();
        let digit = mask
            .iter()
            .position(|m| *m == bits)
            .ok_or_else(|| format!("unknown digit {bits} at {pos},{y}"))?;
        line.push_str(&digit.to_string());
    }
    if line.is_empty() {
        return Err("no digits".into());
    }
    Ok(line)
}

fn screen(
    patch: &Patch,
    mask: &[String],
    images: &BTreeMap<String, Picture>,
    pic: &Picture,
) -> Result<String> {
    if patch.samples.is_empty() {
        return digits(mask, pic, patch.rect);
    }
    let actual = crop(pic, patch.rect)?;
    let mut hits = BTreeSet::new();
    for (id, value) in &patch.samples {
        let reference = images.get(id).ok_or("missing reference picture")?;
        if crop(reference, patch.rect)? == actual {
            hits.insert(value.clone());
        }
    }
    if hits.len() != 1 {
        return Err(format!("{} matches for patch {:?}", hits.len(), patch.rect));
    }
    Ok(hits.pop_first().unwrap())
}

fn fields(game: &Game, panel: &str) -> Result<BTreeSet<String>> {
    let layer = data(game, "layer.toml")?;
    let found = layer
        .get("change")
        .and_then(Value::as_array)
        .ok_or("no changes")?
        .iter()
        .find(|v| {
            v.get("name").and_then(Value::as_str) == Some(panel)
                && v.get("kind").and_then(Value::as_str) == Some("panel")
        })
        .ok_or("no such panel")?;
    let lines = found
        .get("lines")
        .and_then(Value::as_array)
        .ok_or("no panel lines")?;
    let mut names = BTreeSet::new();
    for line in lines {
        for part in line.as_str().ok_or("invalid line")?.split('{').skip(1) {
            names.insert(
                part.strip_prefix("named.")
                    .and_then(|word| word.split_once('}'))
                    .ok_or("panel needs named fields only")?
                    .0
                    .to_owned(),
            );
        }
    }
    if names.is_empty() {
        return Err("empty panel".into());
    }
    Ok(names)
}

fn printed(line: &str, pattern: &str, value: &str) -> bool {
    let needle = pattern.replace("{}", value);
    if value.is_empty() || !pattern.contains("{}") {
        return false;
    }
    line.match_indices(&needle).any(|(i, _)| {
        let end = i + needle.len();
        let next = line[end..].as_bytes().first();
        !needle.as_bytes().last().is_some_and(u8::is_ascii_digit)
            || !next.is_some_and(u8::is_ascii_digit)
    })
}

pub fn run(game: &Game) -> Result<()> {
    if printed("=12", "={}", "1") || printed("=12", "={}", "13") || !printed("=12", "={}", "12") {
        return Err("failed to detect a wrong or truncated display value".into());
    }
    let values = data(game, "values.toml")?;
    let plan: Plan = section(&values, "readout")?
        .clone()
        .try_into()
        .map_err(|e| e.to_string())?;
    let panel = fields(game, &plan.panel)?;
    let mut remaining = panel.clone();
    let schema = data(game, "names.toml")?;
    let reader: Option<Place> = schema
        .get("letters")
        .and_then(Value::as_str)
        .map(str::parse)
        .transpose()?;
    let mut images = BTreeMap::new();
    for patch in plan.compare.iter().flat_map(|q| &q.pixels) {
        for id in patch.samples.keys() {
            if !images.contains_key(id) {
                let mut s = game.load_with(&game.moment(id)?, &bare())?;
                images.insert(id.clone(), s.dots());
            }
        }
    }
    let mut total = 0;
    let mut differences = 0;
    let mut stops = 0;
    for group in &plan.compare {
        for id in &group.moments {
            let mut s = game.load_with(&game.moment(id)?, &bare())?;
            let mut values = BTreeMap::new();
            for key in &panel {
                values.insert(
                    key.clone(),
                    layer::read_name(game, &mut s, key)?.unwrap_or_default(),
                );
            }
            let before = total;
            let mut record = |key: &str, result: Result<bool>| -> Result<()> {
                let value = values
                    .get(key)
                    .ok_or_else(|| format!("no panel field {key}"))?;
                remaining.remove(key);
                if !matches!(result, Ok(true)) {
                    differences += 1;
                    println!("DIFF {id} {key} '{value}' {result:?}");
                }
                total += 1;
                Ok(())
            };
            let pic = s.dots();
            for patch in &group.pixels {
                let key = &patch.field;
                let expected = values.get(key).ok_or("missing pixel field")?;
                record(
                    key,
                    screen(patch, &plan.digits, &images, &pic).map(|actual| actual == *expected),
                )?;
            }
            for view in &group.views {
                let said = scenes::say(
                    &mut s,
                    reader.as_ref().ok_or("no screen reader")?,
                    &view.key,
                    view.ms,
                )?;
                for (key, pattern) in &view.words {
                    let value = values.get(key).ok_or("missing printed field")?;
                    record(key, Ok(printed(&said, pattern, value)))?;
                }
            }
            println!("{id} {} values compared", total - before);
            stops += 1;
        }
    }
    println!("{stops} stops, {total} comparisons, {differences} differences, missing fields: {remaining:?}");
    if differences > 0 || !remaining.is_empty() {
        return Err("panel differs or incomplete".into());
    }
    Ok(())
}
