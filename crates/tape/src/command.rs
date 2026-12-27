use crate::check::Fault;
use crate::plant::Left;
use crate::taking::Taking;
use crate::tape::{Tape, Touch};
use crate::tell::line;
use game::{read, Args, Game};
use session::{Event, Halt, Kinds, Place, Script, Session, Span, What, Where};
use std::path::{Path, PathBuf};
use std::time::Instant;

const NOW: &str = "now";
const A_RUN: u64 = 1000;
const LINES: u64 = 40;
const LEFT_OUT: u64 = 2000;
const USE: &str = "port tape GAME --out FILE [--from NAME] [--stay] [--keys FILE] [--press \"LINE; LINE\"] [--ms N] [--only WHERE/BYTES].. [--kinds LIST]
port tape show FILE [--at WHERE/BYTES].. [--place PLACE].. [--kinds LIST] [--step N] [--from EVENT] [--to EVENT] [--back] [--lines N]
port tape who FILE WHERE/BYTES.. [--kinds LIST]
port tape last FILE WHERE/BYTES [--before EVENT]
port tape steps FILE [--lines N]
port tape ran FILE [--step N]
port tape said FILE \"TEXT\"
port tape check FILE [--plant all]
WHERE: PLACE, @ADDRESS, picture@OFFSET, port@NUMBER. LIST: some of read,write,in,out,call,enter,run";

pub fn command(all: &[String]) -> i32 {
    let done = match all.get(1).map(String::as_str) {
        Some("show") => show(all),
        Some("who") => who(all),
        Some("last") => last(all),
        Some("steps") => steps(all),
        Some("ran") => ran(all),
        Some("said") => said(all),
        Some("check") => check(all),
        Some(_) => take(all),
        None => Err(USE.to_string()),
    };
    match done {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(why) => {
            eprintln!("port: {why}");
            2
        }
    }
}

fn opened(args: &Args) -> Result<Tape, String> {
    Tape::open(Path::new(args.need(2, "the file of the tape")?))
}

fn spans<'a>(texts: impl Iterator<Item = &'a str>) -> Result<Vec<Span>, String> {
    texts.map(str::parse).collect()
}

fn kinds(args: &Args) -> Result<Option<Kinds>, String> {
    args.after("kinds").map(str::parse).transpose()
}

fn keys(game: &Game, args: &Args) -> Result<Script, String> {
    let mut text = match args.after("keys") {
        Some(file) => {
            let given = Path::new(file);
            let path = if given.is_file() { given.to_path_buf() } else { game.path(file) };
            String::from_utf8_lossy(&read(&path)?).into_owned()
        }
        None => String::new(),
    };
    if let Some(lines) = args.after("press") {
        text = format!("{text}\n{}", lines.replace(';', "\n"));
    }
    Script::new(&text)
}

fn play(game: &Game, session: &mut Session, script: &mut Script, ms: Option<u64>) -> Result<(), String> {
    let end = ms.map(|ms| session.clock() + ms);
    loop {
        let left = end.map(|end| end.saturating_sub(session.clock()));
        match session.play(script, None, left)? {
            Halt::Mark(word) => {
                game.keep(&word, &session.save()?)?;
                println!("mark {word}: moment kept at {} ms", session.now());
            }
            _ => return Ok(()),
        }
    }
}

fn take(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["out", "from", "keys", "press", "ms", "only", "kinds"], &["stay"])?;
    let game = Game::open(args.need(1, "the game")?)?;
    let file = PathBuf::from(args.after("out").ok_or("--out FILE is missing: where the tape goes")?);
    let only = spans(args.every("only"))?;
    let usual = if only.is_empty() { Kinds::ALL } else { Kinds::ACCESSES };
    let what = What { kinds: kinds(&args)?.unwrap_or(usual), only };
    let from = args.after("from").unwrap_or(NOW);
    if !game.moment_file(from).is_file() {
        return Err(format!("there is no moment {from}: port start {} first, on the recording core (PORTKIT_CORE=recording)", game.name));
    }
    let mut session = game.load(&game.moment(from)?)?;
    let mut script = keys(&game, &args)?;
    let ms = args.number("ms")?.or(script.is_empty().then_some(A_RUN));
    let (clock, before) = (Instant::now(), session.now());
    let taking = Taking::start(&mut session, &file, &what)?;
    let played = play(&game, &mut session, &mut script, ms);
    let ran = clock.elapsed().as_secs_f64();
    let tape = taking.end(&mut session)?;
    played?;
    if from == NOW && !args.has("stay") {
        if !session.held().is_empty() {
            println!("let go at the end of the command: {}", session.held().join(" "));
            session.blur();
        }
        game.keep(NOW, &session.save()?)?;
    }
    let size = std::fs::metadata(&file).map_or(0, |told| told.len());
    let about = tape.about();
    println!("tape {}: {} events in {} ms of the game, looks {} to {}, {:.1} MB", file.display(), about.events, session.now() - before, about.steps.0, about.steps.1, size as f64 / 1e6);
    println!("took {ran:.1} s, with the closing {:.1} s", clock.elapsed().as_secs_f64());
    Ok(true)
}

fn show(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["at", "place", "kinds", "step", "from", "to", "lines"], &["back"])?;
    let tape = opened(&args)?;
    let places = args.every("place").map(str::parse).collect::<Result<Vec<Place>, _>>()?;
    let mut events = tape.events().within(&spans(args.every("at"))?).kinds(kinds(&args)?.unwrap_or(Kinds::ALL));
    if !places.is_empty() {
        events = events.places(&places);
    }
    if let Some(step) = args.number("step")? {
        events = events.steps(step..step + 1);
    }
    events = events.numbers(args.number("from")?.unwrap_or(0)..args.number("to")?.unwrap_or(u64::MAX));
    if args.has("back") {
        events = events.back();
    }
    let most = args.number("lines")?.unwrap_or(LINES) as usize;
    let mut shown = 0;
    for event in events.by_ref().take(most) {
        println!("{}", line(&tape, &event));
        shown += 1;
    }
    if shown == most && events.next().is_some() {
        println!("... and more (--lines N shows more)");
    }
    if shown == 0 {
        println!("no event of the tape fits");
    }
    Ok(shown > 0)
}

fn told(touch: &Touch) -> String {
    let Touch { who, kind, count, widest, first, last, .. } = touch;
    format!("{who}  {} {count} times, up to {widest} bytes, first {first}, last {last}", kind.word())
}

fn who(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["kinds"], &[])?;
    let tape = opened(&args)?;
    let mut any = false;
    for span in spans(args.from(3).iter().map(String::as_str))? {
        let touched = tape.touched(&span, kinds(&args)?.unwrap_or(Kinds::ACCESSES));
        println!("{span}: {} places", touched.len());
        touched.iter().for_each(|touch| println!("  {}", told(touch)));
        any |= !touched.is_empty();
    }
    Ok(any)
}

fn last(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["before"], &[])?;
    let tape = opened(&args)?;
    let span: Span = args.need(3, "WHERE/BYTES")?.parse()?;
    let before = args.number("before")?.unwrap_or(u64::MAX);
    let found: Vec<Option<Event>> = (0..span.bytes).map(|byte| tape.last_write(&Span { at: moved(&span, byte), bytes: 1 }, before)).collect();
    let mut shown = 0;
    let mut from = 0;
    while from < found.len() {
        let to = (from..found.len()).take_while(|&byte| found[byte] == found[from]).last().unwrap_or(from) + 1;
        let bytes = if to - from == 1 { format!("byte {from}") } else { format!("bytes {from} to {}", to - 1) };
        match &found[from] {
            Some(event) => {
                println!("{bytes}: {}", line(&tape, event));
                shown += 1;
            }
            None => println!("{bytes}: no write on the tape"),
        }
        from = to;
    }
    Ok(shown > 0)
}

fn moved(span: &Span, by: u32) -> Where {
    match &span.at {
        Where::Place(place) => Where::Place(place.after(by)),
        Where::Address(at) => Where::Address(at + by),
        Where::Picture(at) => Where::Picture(at + by),
        Where::Port(at) => Where::Port(at + by),
    }
}

fn steps(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["lines"], &[])?;
    let tape = opened(&args)?;
    let most = args.number("lines")?.unwrap_or(LINES) as usize;
    for mark in tape.steps().iter().take(most) {
        println!("look {}  {} ms  frame {}  event {}", mark.step, mark.ms, mark.frame, mark.number);
    }
    println!("{} looks on the tape", tape.steps().len().saturating_sub(1));
    Ok(true)
}

fn ran(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["step"], &[])?;
    let tape = opened(&args)?;
    let ran = match args.number("step")? {
        Some(step) => tape.ran_in(step),
        None => tape.ran(),
    };
    ran.iter().for_each(|ran| println!("{}  in {} steps, first {}", ran.place, ran.steps, ran.first));
    println!("{} instructions ran", ran.len());
    Ok(!ran.is_empty())
}

fn said(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &[], &[])?;
    let tape = opened(&args)?;
    let text = args.need(3, "the text as the screen shows it")?;
    let found = tape.said(text);
    for said in &found {
        println!("\"{text}\" read by {}, events {} to {}, {} ms, look {}", tape.who(&said.first), said.first.number, said.last.number, said.first.ms, said.first.step);
        for number in &said.numbers {
            for event in &number.reads {
                let near = if number.just_before { "just before it" } else { "earlier in this step" };
                println!("  {} {near}: {}", number.value, line(&tape, event));
            }
            if number.reads.is_empty() {
                println!("  {}: nobody read this value in this step before its first digit", number.value);
            }
        }
    }
    println!("said {} times on this tape", found.len());
    Ok(!found.is_empty())
}

fn check(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["plant"], &[])?;
    let tape = opened(&args)?;
    let clock = Instant::now();
    let checked = tape.check(None);
    checked.wrong.iter().for_each(|wrong| println!("{wrong}"));
    let verdict = if checked.passed() { "COMPLETE" } else { "NOT COMPLETE" };
    println!("{verdict}: {} events, {} reads, {} writes, {} unlike, {:.1} s", checked.events, checked.reads, checked.writes, checked.unlike, clock.elapsed().as_secs_f64());
    if args.after("plant").is_none() {
        return Ok(checked.passed());
    }
    let mut caught = 0;
    for fault in Fault::ALL {
        let checked = tape.check(Some(fault));
        let Some(event) = checked.planted.and_then(|number| tape.event(number)) else {
            println!("planted: {}: NO ROOM for it on this tape", fault.word());
            continue;
        };
        caught += !checked.passed() as usize;
        println!("planted: {}: {}", fault.word(), if checked.passed() { "NOT CAUGHT" } else { "caught" });
        println!("  at {}", line(&tape, &event));
        checked.wrong.first().into_iter().for_each(|wrong| println!("  {wrong}"));
    }
    println!("{caught} of {} planted faults caught", Fault::ALL.len());
    if let Some(Left { out, caught, same, unread }) = tape.left_out(LEFT_OUT).left {
        println!("{out} single writes left out, spread over the tape: {caught} caught, {same} wrote what was there already, {unread} were written over before anyone read them");
    }
    println!("took {:.1} s", clock.elapsed().as_secs_f64());
    Ok(checked.passed() && caught == Fault::ALL.len())
}
