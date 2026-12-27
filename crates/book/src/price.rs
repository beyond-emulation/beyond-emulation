use super::{
    ledger::{next_id, positive, Book, Row},
    Result, USAGE,
};
use std::collections::{BTreeSet, HashSet};

fn kind_name(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "around" => "around the game",
        "picture" => "on the picture",
        "beside" => "beside the game",
        "inside" => "inside the rules",
        "across" | "across.lend" => "across the structure (lend)",
        "across.move" => "across the structure (move)",
        "across.copy" => "across the structure (lend in rewritten copy)",
        "rewrite.small" => "rewrite (1-15 instructions)",
        "rewrite.medium" => "rewrite (16-49 instructions)",
        "rewrite.large" => "rewrite (50+ instructions)",
        _ => return None,
    })
}

fn sizes(game: &str, table: Option<&str>) -> Result<Option<u32>> {
    let folder = game::games()?.join(game);
    let path = folder.join("sizes.toml");
    if !path.is_file() {
        return Ok(None);
    }
    let data = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data: toml::Table = data
        .parse()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let Some(results) = data.get("result").and_then(|v| v.as_table()) else {
        return Ok(None);
    };
    let name = match table {
        Some(name) => name,
        None if results.len() == 1 => results.keys().next().unwrap(),
        None => return Err("choose a sizes.toml result with --table NAME".into()),
    };
    let Some(found) = results.get(name).and_then(|v| v.as_table()) else {
        return Ok(None);
    };
    let mut places = HashSet::new();
    let mut lists = HashSet::new();
    let mut unknown = 0;
    for (key, value) in found {
        let Some(items) = value.as_array() else {
            continue;
        };
        if key == "to be read" {
            unknown = items.len();
            continue;
        }
        for item in items {
            let site = item
                .as_str()
                .ok_or_else(|| format!("sizes.toml: expected text for {key}"))?;
            if key == "lists" {
                lists.insert(site);
            } else {
                places.insert(site);
            }
        }
    }
    println!("sizes.toml [result.{name}]  {} distinct places + {} lists (candidates), {unknown} to be read",places.len(),lists.len());
    let n = places.len() + lists.len();
    Ok((n > 0).then_some(n as u32))
}

fn history(r: &Row) {
    println!(
        "Measured {} / {}  {} x {} = {} min total ({}), forecast {} min for {}. {}",
        r.game,
        r.work,
        r.count,
        r.kind,
        r.minutes.unwrap(),
        r.result,
        r.forecast,
        r.planned,
        r.source
    );
}

pub fn run(book: &mut Book, game: &str, wish: &str, args: &[&str]) -> Result<()> {
    let (mut kind, mut count, mut table, mut id) = (None, None, None, None);
    for pair in args.chunks(2) {
        match *pair {
            ["--kind", s] if kind.is_none() => kind = Some(s),
            ["--count", s] if count.is_none() => count = Some(positive(s)?),
            ["--table", s] if table.is_none() => table = Some(s),
            ["--id", s] if id.is_none() => id = Some(s),
            _ => return Err(USAGE.into()),
        }
    }
    println!("Unpriced work includes finding a new route and reading limits that show no pattern.");
    let mut kinds = BTreeSet::new();
    if let Some(k) = kind.or_else(|| kind_name(wish).map(|_| wish)) {
        if kind_name(k).is_none() {
            return Err(USAGE.into());
        }
        kinds.insert(if k == "across" { "across.lend" } else { k });
    } else if wish == "rewrite" {
        kinds.extend(["rewrite.small", "rewrite.medium", "rewrite.large"]);
    } else {
        for r in &book.rows {
            if r.game == game && r.work == wish && kind_name(&r.kind).is_some() {
                kinds.insert(&r.kind);
            }
        }
        if kinds.is_empty() {
            return Err(format!("unknown wish, supply --kind\n{USAGE}"));
        }
    }
    if kinds.len() > 1 && (id.is_some() || count.is_some()) {
        return Err("choose a single method or band with --kind".into());
    }
    let mut forecasts = Vec::new();
    for k in kinds {
        let name = kind_name(k).unwrap();
        let structural = k.starts_with("across.");
        let rewrite = k.starts_with("rewrite.");
        if (structural && count.is_some()) || (!structural && table.is_some()) {
            return Err("use --table for structure, --count for other kinds".into());
        }
        let units = if structural {
            "size candidates"
        } else if rewrite {
            "routines"
        } else {
            "places"
        };
        println!("{game} / {wish}  {name}");
        let mut rates = Vec::new();
        for r in &book.rows {
            if r.kind != k || r.minutes.is_none() {
                continue;
            }
            if r.game == game && (r.work == wish || kind_name(wish).is_some()) {
                history(r);
            }
            if r.result == "pass" || rewrite {
                rates.push(r.minutes.unwrap() / r.count as f64);
            }
        }
        let quantity = if structural {
            sizes(game, table)?
        } else {
            Some(count.unwrap_or(1))
        };
        if rewrite {
            println!(
                "Writing per attempt only. Shared preparation and missing play coverage are extra."
            );
        }
        if k == "picture" {
            println!("Picture placement only. Making and approving art is extra.");
        }
        if let Some(n) = quantity {
            println!("Count {n} {units}");
        } else {
            println!("No candidate count. Run port find {game} sizes <table> first.");
        }
        if rates.len() < 3 || quantity.is_none() {
            println!(
                "no price yet ({} measured lines, need at least 3 and a count)",
                rates.len()
            );
            continue;
        }
        let n = quantity.unwrap();
        let rate = rates.iter().sum::<f64>() / rates.len() as f64;
        let low = rates.iter().copied().fold(f64::INFINITY, f64::min) * n as f64;
        let high = rates.iter().copied().fold(0.0, f64::max) * n as f64;
        let total = rate * n as f64;
        if !total.is_finite() || !high.is_finite() {
            return Err("time out of range".into());
        }
        let key = id.map(str::to_owned).unwrap_or_else(next_id);
        let source = format!(
            "price {} lines, mean {rate:.5} min, range {low:.4}..{high:.4} min{}",
            rates.len(),
            table.map_or(String::new(), |s| format!(", table {s}"))
        );
        println!(
            "{n} {units} x {rate:.5} = {total:.4} min, spread {low:.4}..{high:.4} min ({} lines)",
            rates.len()
        );
        forecasts.push(Row::parse(&[
            &key,
            game,
            k,
            wish,
            &n.to_string(),
            &total.to_string(),
            &n.to_string(),
            "-",
            "-",
            "-",
            "pending",
            &source,
        ])?);
    }
    for row in forecasts {
        let key = row.id.clone();
        book.insert(row)?;
        println!("Forecast id {key}");
    }
    Ok(())
}
