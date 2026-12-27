use crate::change::{found, placed, SHARP, SMOOTH, TIMES};
use crate::stage::Stage;
use game::{Args, Game, With};
use machine::RAM;
use session::{Halt, Moment, Picture, Script, Session};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const HOW: &str = "port picture GAME twin --from MOMENT [--keys FILE | --press LINES] [--ms N] [--every MS] [--bare] [--smooth] [--show FOLDER] [--fault late|dot|write]";
const PIECE: u64 = 10;
const REFRESH: usize = 2;
const WRITTEN: usize = 3;
const AGAIN: usize = 60;
const LONGEST: Duration = Duration::from_secs(5);

pub fn keep(path: &Path, picture: &Picture) -> Result<(), String> {
    let wrong = |why: String| format!("{}: {why}", path.display());
    let file = std::fs::File::create(path).map_err(|e| wrong(e.to_string()))?;
    let mut told = png::Encoder::new(std::io::BufWriter::new(file), picture.width as u32, picture.height as u32);
    told.set_color(png::ColorType::Rgb);
    let bytes: Vec<u8> = picture.pixels.iter().flat_map(|dot| [(dot >> 16) as u8, (dot >> 8) as u8, *dot as u8]).collect();
    told.write_header().and_then(|mut to| to.write_image_data(&bytes)).map_err(|e| wrong(e.to_string()))
}

struct Seen {
    ram: Vec<u8>,
    regs: machine::Regs,
    dots: Vec<Picture>,
    later: Vec<Vec<Picture>>,
    shown: usize,
    now: u64,
    took: f64,
}

pub fn settle(stage: &Stage) -> Result<(), String> {
    let begun = Instant::now();
    while !stage.state().settled() {
        if begun.elapsed() > LONGEST {
            return Err("the worker of the picture does not come to an end".into());
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(())
}

struct Way<'a> {
    text: &'a str,
    ms: Option<u64>,
    every: u64,
    show: Option<&'a Path>,
    late: bool,
    write: bool,
}

fn write(session: &mut Session, stage: &Stage) {
    let mut world = session.world();
    for place in stage.plan.camera.iter().flat_map(|camera| &camera.words) {
        if let Some(at) = world.find(place) {
            world.set_word(at, world.word(at) ^ 1);
        }
    }
}

fn play(session: &mut Session, stage: Option<&Arc<Stage>>, way: &Way) -> Result<Seen, String> {
    let mut script = Script::new(way.text)?;
    let from = session.clock();
    let (mut dots, mut later, mut shown): (Vec<Picture>, Vec<Vec<Picture>>, usize) = Default::default();
    let begun = Instant::now();
    while way.ms.map_or(!script.done(session), |ms| session.clock() < from + ms) {
        if let Some(stage) = stage {
            stage.ask();
        }
        if session.play(&mut script, None, Some(PIECE))? == Halt::End {
            break;
        }
        if let Some(after) = later.last_mut().filter(|after| after.len() < REFRESH) {
            after.push(session.dots());
        }
        if (session.clock() - from) % way.every != 0 {
            continue;
        }
        if let Some(stage) = stage.filter(|_| !way.late) {
            settle(stage)?;
        }
        dots.push(session.dots());
        if let Some(stage) = stage.filter(|_| way.write && dots.len() == WRITTEN) {
            write(session, stage);
        }
        if stage.is_none() {
            later.push(Vec::new());
        }
        let finer = session.finer();
        shown += (finer > 1) as usize;
        if let Some(folder) = way.show {
            let mut picture = Picture::default();
            session.picture((TIMES, TIMES), &mut picture);
            let name = if stage.is_some() { "ours" } else { "game" };
            keep(&folder.join(format!("{:06}-{name}.png", session.clock() - from)), &picture)?;
        }
    }
    Ok(Seen { ram: session.machine.memory(RAM).to_vec(), regs: session.registers(), dots, later, shown, now: session.now(), took: begun.elapsed().as_secs_f64() })
}

fn shows(session: &mut Session, stage: &Stage, to_the_end: bool) -> Result<bool, String> {
    let mut script = Script::new("")?;
    for _ in 0..AGAIN {
        stage.ask();
        session.play(&mut script, None, Some(PIECE))?;
        settle(stage)?;
        if session.finer() > 1 && !to_the_end {
            return Ok(true);
        }
    }
    Ok(session.finer() > 1)
}

fn again(kept: &Moment, game: &Game, with: &With) -> Result<Option<bool>, String> {
    let mut new = game.load_with(kept, with)?;
    let Some(view) = found(&new) else { return Ok(None) };
    shows(&mut new, &view.stage, false).map(Some)
}

fn strange(ours: &Picture, plain: &Picture, later: &[Picture]) -> Vec<usize> {
    let near: Vec<&Picture> = std::iter::once(plain).chain(later).filter(|one| one.pixels.len() == ours.pixels.len()).collect();
    (0..ours.pixels.len()).filter(|at| !near.iter().any(|one| one.pixels[*at] == ours.pixels[*at])).collect()
}

pub fn twin(all: &[String]) -> Result<(), String> {
    let args = Args::read(all, &["from", "keys", "press", "ms", "every", "show", "fault"], &["bare", "smooth"])?;
    let game = Game::open(args.need(0, HOW)?)?;
    let text = match (args.after("keys"), args.after("press")) {
        (Some(path), _) => String::from_utf8(game::read(path.as_ref())?).map_err(|e| e.to_string())?,
        (_, Some(lines)) => lines.replace(';', "\n"),
        _ => String::new(),
    };
    let fault = args.after("fault").unwrap_or_default();
    let with = With { bare: args.has("bare"), ..With::default() };
    let moment = game.moment(args.after("from").ok_or(HOW)?)?;
    let show = args.after("show").map(Path::new);
    if let Some(folder) = show {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let way = Way { text: &text, ms: args.number("ms")?, every: args.number("every")?.unwrap_or(100).max(PIECE).next_multiple_of(PIECE), show, late: fault == "late", write: fault == "write" };
    let mut off = game.load_with(&moment, &with)?;
    if found(&off).is_some() {
        off.switch(SHARP, false)?;
        off.switch(SMOOTH, false)?;
    }
    let plain = play(&mut off, None, &way)?;
    drop(off);
    let mut on = game.load_with(&moment, &with)?;
    let view = placed(&mut on, &game)?;
    on.switch(SHARP, true)?;
    on.switch(SMOOTH, args.has("smooth"))?;
    let mut ours = play(&mut on, Some(&view.stage), &way)?;
    if fault == "dot" {
        let middle = ours.dots.len() / 2;
        if let Some(dot) = ours.dots.get_mut(middle).and_then(|picture| picture.pixels.last_mut()) {
            *dot ^= 1;
        }
    }
    let (kept, told) = (on.save()?, on.told());
    let world = shows(&mut on, &view.stage, true)?;
    drop(on);
    let again = again(&kept, &game, &with)?;
    let bytes = plain.ram.iter().zip(&ours.ram).filter(|(a, b)| a != b).count();
    let mut unlike = plain.dots.len().abs_diff(ours.dots.len());
    for (at, ((ours, now), later)) in ours.dots.iter().zip(&plain.dots).zip(&plain.later).enumerate().filter(|one| one.1 .1.len() == REFRESH) {
        let strange = strange(ours, now, later);
        if let Some(first) = strange.first() {
            if unlike == 0 {
                println!("picture {at}: {} dots of our own making, the first at {} across, {} down: {:06X}, the game's {:06X}", strange.len(), first % ours.width, first / ours.width, ours.pixels[*first], now.pixels[*first]);
            }
            unlike += 1;
        }
    }
    println!("{} pictures looked at, {} of them ours; {} ms of the game, {:.1} s untouched, {:.1} s with the switch on", ours.dots.len(), ours.shown, ours.now, plain.took, ours.took);
    println!("memory at the end: {bytes} bytes differ, registers {}, time {} and {}; pictures with a dot that the untouched game shows neither then nor a refresh later: {unlike}", if plain.regs == ours.regs { "equal" } else { "DIFFER" }, plain.now, ours.now);
    for told in told.iter().filter(|told| told.starts_with(SHARP) || told.starts_with(SMOOTH)) {
        println!("{told}");
    }
    println!("kept with the switches on and opened in a new session: {}", match again {
        None => "not looked at, the tool does not offer them",
        Some(true) => "ours again",
        Some(false) if world => "NOT ours",
        Some(false) => "not ours, and the game that went on shows no world there either",
    });
    if again == Some(false) && world {
        return Err("a save opened in a new session does not show our picture again".into());
    }
    if bytes > 0 || unlike > 0 || plain.regs != ours.regs || plain.now != ours.now {
        return Err("with the switch on the game is not the same".into());
    }
    if ours.shown == 0 { Err("the switch was on and showed nothing".into()) } else { Ok(()) }
}
