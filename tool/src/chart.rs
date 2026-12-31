use crate::args::Args;
use crate::drive::{Desk, NOW};
use ::chart::{Chart, Face, Kind, Level, Member, Place, Square};
use game::write;
use std::path::Path;

const SETTLES: u64 = 200;
const HERE: char = '@';

fn sign(kind: Kind) -> char {
    match kind {
        Kind::Plain => '.',
        Kind::Start | Kind::Up => '<',
        Kind::Down => '>',
        Kind::Elevator => 'E',
        Kind::Pit => 'P',
        Kind::Chute => 'C',
        Kind::Spinner => 'O',
        Kind::Dark => 'd',
        Kind::Teleporter => 'T',
        Kind::Message => 'M',
        Kind::Antimagic => 'A',
        Kind::Fight => 'F',
        Kind::Hurt => 'H',
        Kind::Rock => 'R',
    }
}

fn edge(faces: [Option<Face>; 2], wall: char) -> char {
    let known = faces.into_iter().flatten().max_by_key(|face| match face {
        Face::Unknown => 0,
        Face::Open => 1,
        Face::Wall => 2,
        Face::Door => 3,
        Face::Secret => 4,
    });
    match known {
        None | Some(Face::Unknown | Face::Open) => ' ',
        Some(Face::Wall) => wall,
        Some(Face::Door) => 'D',
        Some(Face::Secret) => 'S',
    }
}

fn drawn(level: &Level, place: Option<&Place>) -> Vec<String> {
    let range = |part: fn(&Square) -> i32| {
        let all = || level.squares.iter().map(part);
        all().min().unwrap_or(0)..=all().max().unwrap_or(0)
    };
    let (across, up) = (range(|square| square.x), range(|square| square.y));
    let face = |x: i32, y: i32, which: usize| level.at(x, y).map(|square| square.faces[which]);
    let is_here = |x, y| place.is_some_and(|place| (place.level, place.x, place.y) == (level.number, x, y));
    let mut lines = Vec::new();
    for y in (*up.start() - 1..=*up.end()).rev() {
        let top = across.clone().map(|x| format!("+{}", edge([face(x, y, 0), face(x, y + 1, 2)], '-')));
        lines.push(format!("     {}+", top.collect::<String>()));
        if y < *up.start() {
            break;
        }
        let middle = (*across.start()..=*across.end() + 1).map(|x| {
            let west = edge([face(x, y, 3), face(x - 1, y, 1)], '|');
            let inside = if is_here(x, y) { HERE } else { level.at(x, y).map_or(' ', |square| sign(square.kind)) };
            format!("{west}{inside}")
        });
        lines.push(format!("{y:>4} {}", middle.collect::<String>()));
    }
    lines.push(format!("     {}", across.map(|x| format!("{:>2}", x % 100)).collect::<String>()));
    lines
}

fn told(member: &Member) -> String {
    let Member { name, race, class, alignment, level, hp, hp_max, status, ac, gold, xp, xp_next, spells, items, points, scores, age, is_poisoned, .. } = member;
    let items: Vec<String> = items
        .iter()
        .map(|item| format!("{}{}{}{}", if item.is_equipped { "*" } else { "" }, if item.is_cursed { "-" } else { "" }, if item.is_unknown { "?" } else { "" }, item.name))
        .collect();
    let points: Vec<String> = points.iter().map(|points| format!("{} {}", points.school, points.left.iter().map(i32::to_string).collect::<Vec<_>>().join("/"))).collect();
    let scores: Vec<String> = scores.iter().map(|score| score.value.to_string()).collect();
    format!(
        "{name}: {alignment} {race} {class} level {level}, age {}, {hp}/{hp_max}, {status}{}, AC {ac}, gold {gold}, xp {xp} of {}, scores {}, spells {} [{}], items {}",
        age.map_or("?".to_string(), |age| age.to_string()),
        if *is_poisoned { " poisoned" } else { "" },
        xp_next.map_or("?".to_string(), |next| next.to_string()),
        scores.join(" "),
        spells.len(),
        points.join(", "),
        if items.is_empty() { "none".to_string() } else { items.join(", ") },
    )
}

fn show(chart: &Chart) {
    match &chart.place {
        Some(place) => println!("place: level {}, {} east, {} north, {:?}, {}", place.level, place.x, place.y, place.facing, place.name),
        None => println!("place: none"),
    }
    for level in &chart.levels {
        println!("level {}: {} squares", level.number, level.squares.len());
        drawn(level, chart.place.as_ref()).iter().for_each(|line| println!("{line}"));
        for square in level.squares.iter().filter(|square| square.kind != Kind::Plain) {
            println!("  {} {:?} at {} {}{}{}", sign(square.kind), square.kind, square.x, square.y, if square.text.is_empty() { "" } else { ": " }, square.text);
        }
    }
    chart.party.iter().for_each(|member| println!("{}", told(member)));
    chart.roster.iter().for_each(|member| println!("in town: {}", told(member)));
    for entry in &chart.journal {
        println!("{}. {:?} at level {}, {} {}: {}", entry.number, entry.what, entry.level, entry.x, entry.y, entry.text);
    }
    println!("keys: {}", chart.keys.iter().map(|key| format!("{} {}", key.key, key.text)).collect::<Vec<_>>().join("; "));
    println!("revision {}, {} levels, {} in the party, {} in the journal", chart.revision, chart.levels.len(), chart.party.len(), chart.journal.len());
}

pub fn command(all: &[String]) -> Result<bool, String> {
    let args = Args::read(all, &["file"], &["quiet"])?;
    let desk = Desk::open(&args)?;
    let mut session = desk.game.load(&desk.game.moment(args.word(2).unwrap_or(NOW))?)?;
    let end = session.clock() + SETTLES;
    desk.play(&mut session, &mut desk.script(&args)?, &[], Some(end))?;
    let Some(chart) = layer::chart(&session) else {
        return Err(format!("{} has no chart: its layer.toml has no [chart]", desk.game.title));
    };
    if let Some(file) = args.after("file") {
        write(Path::new(file), chart.written()?.as_bytes())?;
    }
    if !args.has("quiet") {
        show(chart);
    }
    Ok(true)
}
