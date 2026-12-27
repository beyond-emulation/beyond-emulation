mod ledger;
mod price;

use ledger::{next_id, with_book, Book, Row, HEADER};
use std::collections::HashSet;
use std::env;

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "port book list|misses|retry [GAME]
port book add ID GAME KIND WISH COUNT FORECAST_MIN
port book add ID pass|miss MINUTES TRIES MODEL [NOTE [ACTUAL_COUNT]]
port price GAME WISH [--kind KIND] [--count N | --table NAME] [--id ID]
Use a recorded wish or a kind as WISH. Kinds are around, picture, beside, inside,
across.lend, across.move, across.copy, rewrite.small, rewrite.medium, rewrite.large.";

fn add(book: &mut Book, args: &[&str]) -> Result<()> {
    match *args {
        [id, status @ ("pass" | "miss"), minutes, tries, model, ref extra @ ..]
            if extra.len() <= 2 =>
        {
            let note = extra.first().copied().unwrap_or("manual");
            let actual = extra.get(1).copied().unwrap_or("-");
            book.finish(id, &[status, minutes, tries, model, note, actual])?;
        }
        [id, game, kind, work, count, forecast] => {
            let kind = if kind == "across" {
                "across.lend"
            } else {
                kind
            };
            book.insert(Row::parse(&[
                id, game, kind, work, count, forecast, count, "-", "-", "-", "pending", "manual",
            ])?)?;
        }
        _ => return Err(USAGE.into()),
    }
    println!("{}", book.rows.last().unwrap().text());
    Ok(())
}

fn list(book: &Book, action: &str, game: Option<&str>) {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for r in book.rows.iter().rev() {
        if game.is_some_and(|g| g != r.game) {
            continue;
        }
        if action == "retry" && (r.result == "pending" || !seen.insert((&r.game, &r.kind, &r.work)))
        {
            continue;
        }
        if action == "list" || r.result == "miss" {
            rows.push(r);
        }
    }
    println!("{HEADER}");
    for r in rows.into_iter().rev() {
        println!("{}", r.text());
    }
}

pub fn record(line: &game::Line<'_>) -> Result<()> {
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let game = clean(line.game);
    let work = clean(line.work);
    let name = clean(line.name);
    let name = if name.is_empty() { &work } else { &name };
    let minutes = line.minutes.to_string();
    let model = env::var("PORTKIT_MODEL").unwrap_or_else(|_| "unknown".into());
    let result = if line.passed { "pass" } else { "miss" };
    let note = format!("{work} {name} {}", clean(line.note));
    with_book(|book| {
        if let Ok(id) = env::var("PORTKIT_ID") {
            if !book.rows.iter().any(|r| r.id == id && r.game == game) {
                return Err(format!("no forecast {id} for {game}"));
            }
            book.finish(&id, &[result, &minutes, "1", &model, &note, "-"])
        } else {
            let kind = env::var("PORTKIT_KIND").unwrap_or_else(|_| work.clone());
            book.insert(Row::parse(&[
                &next_id(),
                &game,
                &kind,
                name,
                "-",
                "-",
                "1",
                &minutes,
                "1",
                &model,
                result,
                &note,
            ])?)
        }
    })
}

pub fn command(args: &[String]) -> i32 {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let result = with_book(|book| match args.as_slice() {
        ["book", "add", rest @ ..] => add(book, rest),
        ["book", action @ ("list" | "misses" | "retry"), game @ ..] if game.len() <= 1 => {
            list(book, action, game.first().copied());
            Ok(())
        }
        ["price", game, wish, rest @ ..] => price::run(book, game, wish, rest),
        _ => Err(USAGE.into()),
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            if e.contains(USAGE) {
                2
            } else {
                1
            }
        }
    }
}
