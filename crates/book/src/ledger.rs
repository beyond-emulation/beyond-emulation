use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::Result;

pub const HEADER: &str =
    "id\tgame\tkind\twork\tplanned\tforecast\tcount\tminutes\ttries\tmodel\tresult\tsource";

pub struct Row {
    pub id: String,
    pub game: String,
    pub kind: String,
    pub work: String,
    pub planned: String,
    pub forecast: String,
    pub count: u32,
    pub minutes: Option<f64>,
    pub tries: String,
    pub model: String,
    pub result: String,
    pub source: String,
}

pub fn next_id() -> String {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}-{}", t.as_nanos(), std::process::id())
}

pub fn positive(s: &str) -> Result<u32> {
    s.parse()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("expected a positive integer, got {s}"))
}

fn time(s: &str) -> Result<Option<f64>> {
    if s == "-" {
        return Ok(None);
    }
    s.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(Some)
        .ok_or_else(|| format!("bad time in minutes: {s}"))
}

impl Row {
    pub fn parse(fields: &[&str]) -> Result<Self> {
        let [id, game, kind, work, planned, forecast, count, minutes, tries, model, result, source] =
            *fields
        else {
            return Err("expected twelve tab-separated fields".into());
        };
        if fields
            .iter()
            .any(|s| s.trim().is_empty() || s.contains(['\r', '\n', '\t']))
        {
            return Err("empty field or embedded line break or tab".into());
        }
        if planned != "-" {
            positive(planned)?;
        }
        time(forecast)?;
        if tries != "-" {
            positive(tries)?;
        }
        match result {
            "pass" | "miss" => (),
            "pending" if minutes == "-" && tries == "-" => (),
            _ => return Err(format!("bad result for {id}")),
        }
        Ok(Self {
            id: id.into(),
            game: game.into(),
            kind: kind.into(),
            work: work.into(),
            planned: planned.into(),
            forecast: forecast.into(),
            count: positive(count)?,
            minutes: time(minutes)?,
            tries: tries.into(),
            model: model.into(),
            result: result.into(),
            source: source.into(),
        })
    }

    pub fn text(&self) -> String {
        let minutes = self.minutes.map_or_else(|| "-".into(), |n| n.to_string());
        [
            &self.id[..],
            &self.game,
            &self.kind,
            &self.work,
            &self.planned,
            &self.forecast,
            &self.count.to_string(),
            &minutes,
            &self.tries,
            &self.model,
            &self.result,
            &self.source,
        ]
        .join("\t")
    }

    fn legacy(n: usize, fields: &[&str]) -> Result<Self> {
        let [date, game, work, name, minutes, status, note] = *fields else {
            return Err("expected seven fields from game::book".into());
        };
        let result = match status {
            "passed" => "pass",
            "missed" => "miss",
            _ => return Err("unknown result".into()),
        };
        let name = if name.is_empty() { work } else { name };
        Self::parse(&[
            &format!("legacy-{n}"),
            game,
            work,
            name,
            "-",
            "-",
            "1",
            minutes,
            "1",
            "unknown",
            result,
            &format!("lines.txt {date} {note}"),
        ])
    }
}

fn read(path: &Path, legacy: bool) -> Result<Vec<Row>> {
    let data = match fs::read_to_string(path) {
        Ok(data) => data,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut rows = Vec::new();
    for (i, line) in data.lines().enumerate() {
        if line.is_empty() || (i == 0 && line == HEADER) {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        let row = if legacy {
            Row::legacy(i + 1, &fields)
        } else {
            Row::parse(&fields)
        };
        rows.push(row.map_err(|e| format!("{}:{}: {e}", path.display(), i + 1))?);
    }
    Ok(rows)
}

pub struct Book {
    pub rows: Vec<Row>,
    start: usize,
    dirty: bool,
}

impl Book {
    pub fn insert(&mut self, row: Row) -> Result<()> {
        if self.rows.iter().any(|r| r.id == row.id) {
            return Err(format!(
                "{}: forecast locked, use a new id for another attempt",
                row.id
            ));
        }
        self.rows.push(row);
        self.dirty = true;
        Ok(())
    }

    pub fn finish(&mut self, id: &str, outcome: &[&str]) -> Result<()> {
        let i = self
            .rows
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| format!("no forecast for {id}"))?;
        let r = &self.rows[i];
        if i < self.start || r.result != "pending" {
            return Err(format!("{id}: result already recorded"));
        }
        let [result, minutes, tries, model, note, actual] = *outcome else {
            return Err("missing outcome".into());
        };
        if !matches!(result, "pass" | "miss") || time(minutes)?.is_none() || model == "-" {
            return Err("supply pass or miss, minutes and model".into());
        }
        positive(tries)?;
        let count = if actual == "-" { &r.planned } else { actual };
        let finished = Row::parse(&[
            id,
            &r.game,
            &r.kind,
            &r.work,
            &r.planned,
            &r.forecast,
            count,
            minutes,
            tries,
            model,
            result,
            &format!("{} | {note}", r.source),
        ])?;
        self.rows.remove(i);
        self.rows.push(finished);
        self.dirty = true;
        Ok(())
    }
}

pub fn with_book<T>(action: impl FnOnce(&mut Book) -> Result<T>) -> Result<T> {
    let folder = game::games()?
        .parent()
        .ok_or("the game folders have no folder above them")?
        .join("book");
    let error = |e: std::io::Error| format!("{}: {e}", folder.display());
    fs::create_dir_all(&folder).map_err(error)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join("work.lock"))
        .map_err(error)?;
    lock.lock().map_err(error)?;
    let mut rows = read(&folder.join("seed.tsv"), false)?;
    rows.extend(read(&folder.join("lines.txt"), true)?);
    let start = rows.len();
    let path = folder.join("work.tsv");
    rows.extend(read(&path, false)?);
    let mut ids = HashSet::new();
    for r in &rows {
        if !ids.insert(&r.id) {
            return Err(format!("duplicate book id {}", r.id));
        }
    }
    let mut book = Book {
        rows,
        start,
        dirty: false,
    };
    let answer = action(&mut book)?;
    if book.dirty {
        let mut text = format!("{HEADER}\n");
        for r in &book.rows[start..] {
            text.push_str(&r.text());
            text.push('\n');
        }
        game::write(&path, text.as_bytes())?;
    }
    Ok(answer)
}
