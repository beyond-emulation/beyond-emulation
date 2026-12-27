use crate::store::games;
use std::io::Write;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Line<'a> {
    pub game: &'a str,
    pub work: &'a str,
    pub name: &'a str,
    pub minutes: f64,
    pub passed: bool,
    pub note: &'a str,
}

pub type Sink = fn(&Line) -> Result<(), String>;

static SINK: OnceLock<Sink> = OnceLock::new();

pub fn set_book_sink(sink: Sink) {
    let _ = SINK.set(sink);
}

fn today() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let days = seconds / 86400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let month = (5 * rest + 2) / 153;
    let (day, month) = (rest - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{:04}-{month:02}-{day:02} {:02}:{:02}Z", era * 400 + year + (month <= 2) as u64, seconds / 3600 % 24, seconds / 60 % 60)
}

pub fn book(line: &Line) -> Result<(), String> {
    match SINK.get().map_or(Ok(false), |sink| sink(line).map(|_| true)) {
        Ok(true) => Ok(()),
        Ok(false) => as_text(line),
        Err(why) => as_text(line).and(Err(format!("the book did not take the line, it is kept as text: {why}"))),
    }
}

fn as_text(line: &Line) -> Result<(), String> {
    let folder = games()?.parent().map(|kit| kit.join("book")).ok_or("the game folders have no folder above them")?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join("lines.txt");
    let clean = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let fields = [today(), clean(line.game), clean(line.work), clean(line.name), format!("{:.1}", line.minutes), if line.passed { "passed" } else { "missed" }.to_string(), clean(line.note)];
    let cannot = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(&path).map_err(cannot)?;
    file.write_all((fields.join("\t") + "\n").as_bytes()).map_err(cannot)
}
