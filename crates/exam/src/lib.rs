mod examiner;
mod lab;
mod law;
mod ledger;
mod plays;
mod position;
mod record;
mod report;
mod union;

use game::{Args, Game};
use plays::Play;
use session::{Kind, What};
use std::path::{Path, PathBuf};
use union::{Line, Named, Union};

const USAGE: &str = "port exam GAME [--ledger FILE] [--lawed FILE] [--keep] | ledger [--play NAME] [--kept FOLDER] [--share K/N] [--ms N] [--out FILE] | whole [NAME] [--jobs N] [--kept FOLDER] [--run NAME] | loop [--ledger FILE] | reach NAME [--play NAME] [--stretch N] [--points --ms N] | walk NAME --from MOMENT --keys A,B.. [--steps N] [--seed N] [--ms N] [--hold] [--frames] | position RECORD [--top N] | changes RECORD [--top N] | search RECORD HEXBYTES.. [--step N] | table RECORD [NAME=]PLACE/BYTES.. [--changed] | laws FILE.. --record NAME.. [--records PREFIX] [--learn A-B] [--learn-on RECORD].. [--examine A-B] [--lawed FILE] [--leak] | check --from MOMENT [--ms N] [--plant HEXADDRESS] | try --from MOMENT [--set PLACE=VALUE].. [--sweep PLACE=A..B | --scan PLACE/COUNT=VALUE] [--key KEY[,KEY..]] [--read [NAME=]PLACE/BYTES].. [--record NAME] [--frames]";
pub const LOW_MEMORY: usize = 0x11_0000;

pub fn listened() -> What {
    What { kinds: [Kind::Read, Kind::Write, Kind::In, Kind::Call, Kind::Back, Kind::Enter, Kind::Leave].into_iter().collect(), only: Vec::new() }
}

fn measure(game: &Game, play: &Play, named: &[Named], union: &mut Union, keep: bool) -> Result<(), String> {
    let mut session = play.open(game)?;
    let mut maker = record::Maker::begin(&mut session, &play.name, play.number)?;
    let mut last = String::new();
    let played = play.drive(&mut session, |session, key| {
        if let Some(key) = key {
            maker.cut(session, &last);
            last = key.to_string();
        }
        Ok(())
    });
    maker.cut(&session, &last);
    let (record, tracker) = maker.end(&mut session)?;
    played?;
    if keep {
        record.write(&lab::record_file(game, &play.name))?;
    }
    let tracker = tracker.borrow();
    let reached = play.reached(&session).map_or("-", |reached| if reached { "equal" } else { "apart" });
    let line = Line { name: play.name.clone(), ms: session.clock(), looks: tracker.looks, events: tracker.events, accesses: tracker.accesses, reached: reached.to_string(), ..Line::default() };
    union.fold(&tracker, &session, named, line);
    let line = union.plays.last().unwrap();
    println!("{} {} ms, {} looks, {} passes, {} events, {} steps of the player, carried by pass {} by look {}, save {}", line.name, line.ms, line.looks, line.steps[0], line.events, record.steps.len(), line.carried[0], line.carried[1], line.reached);
    Ok(())
}

fn share(told: Option<&str>) -> Result<(usize, usize), String> {
    let Some(told) = told else { return Ok((0, 1)) };
    let odd = || format!("--share {told}: K/N is wanted");
    let (which, of) = told.split_once('/').ok_or_else(odd)?;
    let (which, of): (usize, usize) = (which.parse().map_err(|_| odd())?, of.parse().map_err(|_| odd())?);
    if of == 0 || which >= of {
        return Err(odd());
    }
    Ok((which, of))
}

fn run_folder(game: &Game, told: Option<&str>) -> Result<PathBuf, String> {
    let name = match told {
        Some(name) => name.to_string(),
        None => format!("run-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs()),
    };
    let folder = game.out.join("exam").join(name);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder)
}

fn newest(game: &Game) -> Result<PathBuf, String> {
    let pointer = game.out.join("exam").join("newest.txt");
    let told = String::from_utf8(game::read(&pointer)?).map_err(|e| e.to_string())?;
    Ok(PathBuf::from(told.trim()))
}

fn ledger_file(game: &Game, args: &Args) -> Result<PathBuf, String> {
    match args.after("ledger") {
        Some(file) => Ok(PathBuf::from(file)),
        None => newest(game),
    }
}

fn ledger(game: &Game, args: &Args) -> Result<(), String> {
    ledger::planted()?;
    let named = union::names(game)?;
    let mut union = Union::new();
    let mut plays = Vec::new();
    match args.after("play") {
        None => plays.push(plays::points(game, args.number("ms")?)?),
        Some(name) => {
            let (which, of) = share(args.after("share"))?;
            let kept = plays::kept_folder(game, name, args.after("kept"));
            plays = plays::chain(game, name, &kept, |stretch| stretch % of == which)?;
        }
    }
    for play in &plays {
        measure(game, play, &named, &mut union, args.has("keep-records")).map_err(|e| format!("{}: {e}", play.name))?;
    }
    let out = match args.after("out") {
        Some(out) => PathBuf::from(out),
        None => run_folder(game, None)?.join("ledger.txt"),
    };
    union.write(&out)?;
    println!("ledger written: {}", out.display());
    Ok(())
}

fn whole(game: &Game, args: &Args) -> Result<(), String> {
    let name = args.word(1).unwrap_or("ending");
    let jobs = args.number("jobs")?.unwrap_or(4).clamp(1, 10) as usize;
    let folder = run_folder(game, args.after("run"))?;
    let tool = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut children = Vec::new();
    for job in 0..jobs {
        let part = folder.join(format!("part-{job}.txt"));
        let log = std::fs::File::create(folder.join(format!("part-{job}.log"))).map_err(|e| e.to_string())?;
        let mut command = std::process::Command::new(&tool);
        command.args(["exam", &game.name, "ledger", "--play", name, "--share", &format!("{job}/{jobs}"), "--out"]).arg(&part);
        if let Some(kept) = args.after("kept") {
            command.args(["--kept", kept]);
        }
        if args.has("keep-records") {
            command.arg("--keep-records");
        }
        command.stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log).stdin(std::process::Stdio::null());
        children.push((part, command.spawn().map_err(|e| format!("a job was refused, stopping: {e}"))?));
    }
    let mut union = Union::new();
    let mut failed = Vec::new();
    for (job, (part, mut child)) in children.into_iter().enumerate() {
        let ended = child.wait().map_err(|e| e.to_string())?;
        if !ended.success() {
            failed.push(job);
            continue;
        }
        union.merge(&Union::read(&part)?);
    }
    if !failed.is_empty() {
        return Err(format!("jobs {failed:?} failed, see part-N.log in {}", folder.display()));
    }
    if args.has("points") {
        measure(game, &plays::points(game, None)?, &union::names(game)?, &mut union, false)?;
    }
    let file = folder.join("ledger.txt");
    union.write(&file)?;
    game::write(&game.out.join("exam").join("newest.txt"), file.to_string_lossy().as_bytes())?;
    report::score(game, &union, &folder, &Default::default(), args.has("keep"))
}

fn lawed(args: &Args) -> Result<std::collections::BTreeSet<u32>, String> {
    let Some(file) = args.after("lawed") else { return Ok(Default::default()) };
    let text = String::from_utf8(game::read(Path::new(file))?).map_err(|e| e.to_string())?;
    text.split_whitespace().map(|at| u32::from_str_radix(at, 16).map_err(|_| format!("{file}: {at} is no address"))).collect()
}

fn execute(all: &[String]) -> Result<i32, String> {
    let [_, name, rest @ ..] = all else { return Err(USAGE.into()) };
    let game = Game::open(name)?;
    let valued = ["play", "kept", "share", "ms", "out", "jobs", "run", "ledger", "stretch", "from", "keys", "steps", "seed", "key", "set", "sweep", "scan", "read", "record", "records", "learn", "learn-on", "examine", "lawed", "top", "then", "step", "plant"];
    let args = Args::read(rest, &valued, &["points", "keep", "leak", "long", "changed", "keep-records", "frames", "hold"])?;
    match args.word(0) {
        None => {
            let file = ledger_file(&game, &args)?;
            report::score(&game, &Union::read(&file)?, file.parent().unwrap_or(Path::new(".")), &lawed(&args)?, args.has("keep"))
        }
        Some("ledger") => ledger(&game, &args),
        Some("whole") => whole(&game, &args),
        Some("loop") => report::looked(&Union::read(&ledger_file(&game, &args)?)?),
        Some("reach") => lab::reach(&game, &args),
        Some("walk") => lab::walk(&game, &args),
        Some("position") => position::position(&game, &args),
        Some("try") => lab::tried(&game, &args),
        Some("table") => lab::table(&game, &args),
        Some("changes") => lab::changes(&game, &args),
        Some("search") => lab::search(&game, &args),
        Some("laws") => return lab::laws(&game, &args),
        Some("check") => return lab::check(&game, &args),
        Some(_) => Err(USAGE.into()),
    }
    .map(|()| 0)
}

pub fn command(args: &[String]) -> i32 {
    match execute(args) {
        Ok(code) => code,
        Err(why) if why == USAGE => {
            eprintln!("{USAGE}");
            2
        }
        Err(why) => {
            eprintln!("port: {why}");
            1
        }
    }
}
