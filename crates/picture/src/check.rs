use crate::between::Between;
use crate::plain::{unlike, Tables};
use crate::plan::{Plan, FILE};
use crate::scene::{Eye, Face, Line, Linear, Round, Scene, TOP, WORLD};
use crate::trial::live;
use crate::twin::twin;
use game::{Args, Game, With};
use machine::Regs;
use session::{Halt, Place, Script, Session};
use std::collections::BTreeMap;
use std::time::Instant;

const LEAST_WAY: f32 = 2.0;
const MOST_WAY: f32 = 80.0;
const FEW_WAYS: usize = 100;
const MIXED: f32 = 1.0;
const OWN_WAY: f32 = 0.1;
const OFF_MIDDLE: f32 = 0.1;
const FEW_DOTS: usize = 100;
const OTHER_COLOUR: u8 = 10;
const MUCH: f64 = 0.01;
const MANY_STEPS: f64 = 0.25;
const SLACK: f32 = 3.0;
const OTHER_SHARES: [f64; 5] = [0.13, 0.31, 0.62, 0.77, 0.94];
const HOW: &str = "port picture GAME list|between [--from MOMENT] [--keys FILE | --press LINES | --route] [--steps N] [--every N] [--put PLACE=NUMBER,..] [--bare] [--fault start|face|colour|disc|ring|share|still|things] [--show FILE]";
const PATIENCE: u64 = 3000;
const NAMES: [(&str, &str); 3] = [(".", "period"), (",", "comma"), ("/", "slash")];

pub fn route(game: &Game) -> Result<String, String> {
    let told = game.data("cards/judge.toml")?.ok_or("no route of the judge")?;
    let keys = told.get("keys").and_then(toml::Value::as_str).ok_or("the judge's route has no keys")?;
    let mut open: BTreeMap<&str, &str> = BTreeMap::new();
    let mut lines = String::new();
    for word in keys.split_whitespace() {
        let (at, key) = word.split_once('/').ok_or_else(|| format!("{word} is no key of a route"))?;
        let name = &key[1..];
        if key.starts_with('+') {
            open.insert(name, at);
        } else if let Some(from) = open.remove(name) {
            let name = NAMES.iter().find(|one| one.0 == name).map_or(name, |one| one.1);
            lines += &format!("{from} {at} {name}\n");
        }
    }
    Ok(lines)
}

pub fn list(all: &[String]) -> Result<(), String> {
    let mut run = begin(all)?;
    let fault = run.args.after("fault").unwrap_or_default().to_string();
    if fault == "start" {
        run.plan.start[0] ^= 0x4000;
    }
    let every = run.args.number("every")?.unwrap_or(1).max(1);
    let (mut eye, mut scene, mut tables) = (Eye::default(), Scene::default(), Tables::default());
    let (mut seen, mut looked, mut wrong, mut wrongs, mut open) = (0u64, 0u64, 0usize, 0usize, 0usize);
    let (mut faces, mut lines, mut worlds, mut tops, mut took) = (0usize, 0usize, 0usize, 0usize, 0f64);
    let mut torn = Torn::default();
    let mut most_faces = 0;
    let mut apart: Vec<f32> = Vec::new();
    while let Some((ram, regs, places)) = run.next(seen)? {
        seen += 1;
        if seen % every != 0 || !matches!(run.play.play_to(&mut run.script, std::slice::from_ref(&run.plan.done), Some(PATIENCE))?, Halt::Place) {
            continue;
        }
        let (plan, play) = (&run.plan, &mut run.play);
        let begun = Instant::now();
        eye.take(&ram, &regs, &places);
        let window = eye.look(plan, &mut scene, true, None).map_err(|why| format!("picture {seen}, at {} ms: {why}", play.clock()))?;
        took += begun.elapsed().as_secs_f64() * 1000.0;
        let size = plan.dots.0 * plan.dots.1;
        let theirs = play.machine.memory(machine::RAM)[window..window + size].to_vec();
        for (mark, (ours, theirs)) in scene.marks.iter_mut().zip(eye.side.ram[window..window + size].iter().zip(&theirs)) {
            if ours != theirs {
                *mark = TOP;
            }
        }
        match (fault.as_str(), scene.faces.last_mut()) {
            ("face", _) => drop(scene.faces.pop()),
            ("colour", Some(face)) => face.colour ^= 1,
            ("disc", _) => scene.faces.iter_mut().filter_map(|face| face.round.as_mut()).take(1).for_each(|round| round.far += 1),
            _ => {}
        }
        let mut ours = ram[window..window + size].to_vec();
        tables.draw(&scene, plan, &mut ours);
        let bad = unlike(&scene, &ours, &theirs);
        looked += 1;
        wrong += bad.len();
        wrongs += !bad.is_empty() as usize;
        if !bad.is_empty() && wrongs <= 3 {
            let first: Vec<_> = bad.iter().take(3).map(|at| (at % plan.dots.0, at / plan.dots.0, ours[*at], theirs[*at])).collect();
            println!("picture {seen}, at {} ms: {} dots differ, first (across, down, ours, the game's) {first:?}", play.clock(), bad.len());
        }
        faces += scene.faces.len();
        lines += scene.lines.len();
        most_faces = most_faces.max(scene.faces.len());
        worlds += scene.marks.iter().filter(|mark| **mark == WORLD).count();
        tops += scene.marks.iter().filter(|mark| **mark == TOP).count();
        torn.look(&scene, &tables, seen, fault == "ring");
        for face in &scene.faces {
            let ring = scene.ring(face);
            open += (ring.last().map(|line| line.to) != ring.first().map(|line| line.from)) as usize;
            for line in ring {
                apart.push((line.from[0] as f32 - line.exact[0][0]).abs().max((line.from[1] as f32 - line.exact[0][1]).abs()));
            }
        }
    }
    if looked == 0 {
        return Err("no picture of the world was drawn".into());
    }
    let each = |all: usize| all as f64 / looked as f64;
    apart.sort_by(f32::total_cmp);
    let part = |share: f64| apart.get(((apart.len().max(1) - 1) as f64 * share) as usize).copied().unwrap_or(0.0);
    println!("{looked} pictures of {seen}; in each {:.0} faces (at most {most_faces}), {:.0} lines, {:.0} dots of the world, {:.0} laid on top; {:.2} ms", each(faces), each(lines), each(worlds), each(tops), took / looked as f64);
    println!("exact corners against the game's: half within {:.2} of a dot, 99 of 100 within {:.2}, the furthest {:.2}; faces that do not close: {open}", part(0.5), part(0.99), part(1.0));
    let torn = torn.told();
    println!("dots that differ from the game's: {wrong}, in {wrongs} pictures");
    if wrong == 0 {
        torn?;
    }
    if wrong > 0 { Err(format!("the list is not complete: {wrong} dots differ")) } else { Ok(()) }
}

fn enclosed(ring: &[Line]) -> (f32, f32) {
    let mut spots: Vec<[f32; 2]> = ring.iter().flat_map(|line| [line.from, line.to]).map(|spot| spot.map(|one| one as f32)).collect();
    spots.dedup();
    let next = |at: usize| spots[(at + 1) % spots.len()];
    let [wide, high] = [0, 1].map(|axis| spots.iter().fold([f32::MAX, f32::MIN], |ends, spot| [ends[0].min(spot[axis]), ends[1].max(spot[axis])])).map(|[least, most]| (most - least).max(0.0));
    let top = spots.iter().map(|spot| spot[1]).fold(f32::MAX, f32::min);
    let area = (0..high as usize).map(|row| {
        let middle = top + row as f32 + 0.5;
        let mut ends = [0.0; 2];
        for (a, b) in (0..spots.len()).map(|at| (spots[at], next(at))).filter(|(a, b)| (a[1] <= middle) != (b[1] <= middle)) {
            ends[(a[1] < b[1]) as usize] = a[0] + (middle - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
        }
        (ends[1] - ends[0]).abs()
    });
    (area.sum(), SLACK * (wide + high) + SLACK)
}

#[derive(Default)]
struct Torn {
    count: usize,
    first: String,
}

impl Torn {
    fn look(&mut self, scene: &Scene, tables: &Tables, picture: u64, cut: bool) {
        for (at, (face, filled)) in scene.faces.iter().zip(&tables.filled).enumerate().filter(|one| one.1 .0.round.is_none()) {
            let ring = scene.ring(face);
            let (area, slack) = enclosed(if cut { &ring[ring.len().min(1)..] } else { ring });
            if (*filled as f32 - area).abs() > slack {
                self.count += 1;
                if self.first.is_empty() {
                    let edges: Vec<String> = scene.of(face).iter().map(|line| format!("{:?}>{:?}", line.from, line.to)).collect();
                    self.first = format!(", first in picture {picture}: face {at}, {filled} dots filled, {area:.0} within its corners, rows {:?}, edges {}", face.rows, edges.join(" "));
                }
            }
        }
    }

    fn told(&self) -> Result<(), String> {
        println!("faces whose corners do not enclose what the game fills: {}{}", self.count, self.first);
        if self.count > 0 { Err(format!("{} faces have other corners than the game fills", self.count)) } else { Ok(()) }
    }
}

struct Run {
    game: Game,
    plan: Plan,
    play: Session,
    script: Script,
    steps: Option<u64>,
    puts: Vec<(Place, u16)>,
    args: Args,
}

fn puts(text: &str) -> Result<Vec<(Place, u16)>, String> {
    let one = |word: &str| {
        let (place, value) = word.split_once('=').ok_or_else(|| format!("{word} is no PLACE=NUMBER"))?;
        Ok((place.parse()?, value.parse::<i32>().map_err(|e| format!("{word}: {e}"))? as u16))
    };
    text.split(',').filter(|word| !word.is_empty()).map(one).collect()
}

fn begin(all: &[String]) -> Result<Run, String> {
    let args = Args::read(all, &["from", "keys", "press", "steps", "every", "fault", "show", "put"], &["bare", "route"])?;
    let game = Game::open(args.need(0, HOW)?)?;
    let plan = Plan::read(&game)?.ok_or_else(|| format!("{} has no {FILE}", game.name))?;
    let text = match (args.after("keys"), args.after("press")) {
        _ if args.has("route") => route(&game)?,
        (Some(path), _) => String::from_utf8(game::read(path.as_ref())?).map_err(|e| e.to_string())?,
        (_, Some(lines)) => lines.replace(';', "\n"),
        _ => String::new(),
    };
    let with = With { bare: args.has("bare"), ..With::default() };
    let play = match args.after("from") {
        Some(name) => game.load_with(&game.moment(name)?, &with)?,
        None => game.start_with(&with)?,
    };
    let steps = args.number("steps")?;
    Ok(Run { script: Script::new(&text)?, puts: puts(args.after("put").unwrap_or_default())?, game, plan, play, steps, args })
}

struct Kept {
    ram: Vec<u8>,
    regs: Regs,
    places: Linear,
    scene: Scene,
    dots: Vec<u8>,
}

impl Run {
    fn next(&mut self, seen: u64) -> Result<Option<(Vec<u8>, Regs, Linear)>, String> {
        if self.steps.is_some_and(|steps| seen >= steps) {
            return Ok(None);
        }
        loop {
            match self.play.play_to(&mut self.script, std::slice::from_ref(&self.plan.from), self.steps.map(|_| PATIENCE))? {
                Halt::Place => break,
                Halt::Mark(_) => continue,
                _ => return Ok(None),
            }
        }
        let regs = self.play.registers();
        let ram = self.play.machine.memory(machine::RAM).to_vec();
        let mut world = self.play.world();
        let places = Linear::new(&self.plan, |place| world.find(place)).ok_or("the program is not in memory")?;
        for (place, value) in &self.puts {
            let at = world.find(place).ok_or_else(|| format!("{place} is not in memory"))?;
            world.set_word(at, *value);
        }
        Ok(Some((ram, regs, places)))
    }
}

fn strange(ours: &[u8], theirs: &[u8], colours: &[[u8; 3]], width: usize) -> usize {
    let far = |at: usize| ours[at] != theirs[at] && colours[ours[at] as usize].iter().zip(&colours[theirs[at] as usize]).any(|(a, b)| a.abs_diff(*b) > OTHER_COLOUR);
    (0..ours.len() - width - 1).filter(|at| at % width + 1 < width && [0, 1, width, width + 1].iter().all(|more| far(at + more))).count()
}

fn exactly(scene: &Scene) -> Scene {
    let mut out = scene.clone();
    let whole = |spot: [f32; 2]| spot.map(|one| one.floor() as i16);
    for line in &mut out.lines {
        [line.from, line.to] = line.exact.map(whole);
    }
    for face in &mut out.faces {
        let rows = out.lines[face.first as usize..face.after as usize].iter().filter(|line| line.from[1] != line.to[1]).flat_map(|line| [line.from[1], line.to[1]]);
        face.rows = rows.fold([i16::MAX, i16::MIN], |[least, most], row| [least.min(row), most.max(row)]);
        if let Some(round) = &mut face.round {
            let [x, y, far] = round.exact.map(|one| one.floor() as i16);
            (round.middle, round.far) = ([x, y], far);
        }
    }
    out
}

fn widest(scene: &mut Scene) {
    let size = |face: &Face| {
        let (low, high) = scene.of(face).iter().fold((i16::MAX, i16::MIN), |(low, high), line| (low.min(line.from[0]), high.max(line.from[0])));
        (high as i32 - low as i32).max(0) * (face.rows[1] as i32 - face.rows[0] as i32).max(0)
    };
    if let Some(at) = (0..scene.faces.len()).max_by_key(|at| size(&scene.faces[*at])) {
        scene.faces.remove(at);
    }
}

fn spots(scene: &Scene, face: &Face) -> Vec<[f32; 2]> {
    match &face.round {
        Some(Round { exact: [x, y, far], .. }) => vec![[*x, *y], [x + far, *y]],
        None => scene.ring(face).iter().map(|line| line.exact[0]).collect(),
    }
}

fn corners(scene: &Scene) -> Vec<[f32; 2]> {
    scene.faces.iter().flat_map(|face| spots(scene, face)).collect()
}

fn whole(face: &Face) -> (u8, [i16; 2], u32, u32, Option<([i16; 2], i16)>) {
    (face.colour, face.rows, face.first, face.after, face.round.map(|round| (round.middle, round.far)))
}

fn apart(a: &Scene, b: &Scene, into: &mut Vec<f32>) -> bool {
    let same = a.faces.len() == b.faces.len() && a.faces.iter().zip(&b.faces).all(|(a, b)| a.colour == b.colour);
    let (one, two) = (corners(a), corners(b));
    if !same || one.len() != two.len() {
        return false;
    }
    into.extend(one.iter().zip(&two).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])));
    true
}

fn matched(a: &Scene, b: &Scene) -> Vec<Option<usize>> {
    let key = |scene: &Scene| scene.faces.iter().map(|face| (face.colour, face.round.is_some(), spots(scene, face).len())).collect::<Vec<_>>();
    let (one, two) = (key(a), key(b));
    let wide = two.len() + 1;
    let mut best = vec![0u16; (one.len() + 1) * wide];
    for i in (0..one.len()).rev() {
        for j in (0..two.len()).rev() {
            best[i * wide + j] = if one[i] == two[j] { best[(i + 1) * wide + j + 1] + 1 } else { best[(i + 1) * wide + j].max(best[i * wide + j + 1]) };
        }
    }
    let (mut with, mut i, mut j) = (vec![None; one.len()], 0, 0);
    while i < one.len() && j < two.len() {
        if one[i] == two[j] {
            with[i] = Some(j);
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * wide + j] >= best[i * wide + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    with
}

fn ring(scene: &Scene, face: usize) -> Vec<[f32; 2]> {
    spots(scene, &scene.faces[face])
}

#[derive(Default)]
struct Ways {
    at: Vec<f32>,
    off: Vec<f32>,
}

fn way(steps: [&Scene; 3], made: &Scene, right: &Scene, only: Option<&Scene>, into: &mut Ways) {
    let [first, real, last, made_by, others] = [Some(steps[0]), Some(steps[1]), Some(steps[2]), Some(made), only].map(|scene| scene.map(|scene| (scene, matched(right, scene))));
    let whole = |of: &Option<(&Scene, Vec<Option<usize>>)>, face: usize| of.as_ref().and_then(|(scene, with)| with[face].map(|at| ring(scene, at)));
    for face in 0..right.faces.len() {
        if only.is_some() {
            let own = ring(right, face);
            let Some(other) = whole(&others, face) else { continue };
            if own.iter().zip(&other).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < OWN_WAY) {
                continue;
            }
        }
        let (Some(from), Some(to), Some(at)) = (whole(&first, face), whole(&last, face), whole(&made_by, face)) else { continue };
        let middle = whole(&real, face).unwrap_or_default();
        for (which, ((from, to), at)) in from.iter().zip(&to).zip(&at).enumerate() {
            let (x, y) = (to[0] - from[0], to[1] - from[1]);
            let long = x.hypot(y);
            if !(LEAST_WAY..MOST_WAY).contains(&long) {
                continue;
            }
            let part = |at: &[f32; 2]| ((at[0] - from[0]) * x + (at[1] - from[1]) * y) / (long * long);
            into.at.push(part(at));
            into.off.extend(middle.get(which).map(|real| part(at) - part(real)));
        }
    }
}

fn judged(what: &str, ways: &mut Ways) -> Result<(), String> {
    let [tenth, middle, ninth] = [0.1, 0.5, 0.9].map(|part| share(&mut ways.at, part));
    let off = share(&mut ways.off, 0.5);
    let can = ways.off.len() >= FEW_WAYS && ninth - tenth < MIXED;
    let told = if can { "" } else { " (too few or too mixed to judge)" };
    println!("asked for half of the way, {} corners of {what} lie at {middle:.3} of it, 8 of 10 between {tenth:.3} and {ninth:.3}; past the real ones by {off:.3}{told}", ways.at.len());
    if can && (middle - 0.5).abs() > OFF_MIDDLE && off.abs() > OFF_MIDDLE { Err(format!("{what} in between does not lie half-way")) } else { Ok(()) }
}

fn share(all: &mut [f32], part: f64) -> f32 {
    all.sort_by(f32::total_cmp);
    all.get(((all.len().max(1) - 1) as f64 * part) as usize).copied().unwrap_or(0.0)
}

pub fn between(all: &[String]) -> Result<(), String> {
    let mut run = begin(all)?;
    let fault = run.args.after("fault").unwrap_or_default().to_string();
    let half = match fault.as_str() {
        "share" => 0.7,
        "still" => 1.0,
        _ => 0.5,
    };
    let (mut eye, mut tables) = (Eye::default(), Tables::default());
    let mut kept: Vec<Kept> = Vec::new();
    let (mut seen, mut looked, mut cut, mut alike, mut moved) = (0u64, 0usize, 0usize, 0usize, 0usize);
    let (mut made, mut steps, mut ends) = (Vec::new(), Vec::new(), 0usize);
    let (mut off, mut off_steps, mut took) = (0usize, 0usize, 0f64);
    let (mut ways, mut things, mut torn) = (Ways::default(), Ways::default(), Torn::default());
    let mut own: Vec<usize> = Vec::new();
    while let Some((ram, regs, places)) = run.next(seen)? {
        seen += 1;
        let world = run.play.world();
        let whole_between = Between::new(&run.plan, |place| world.find(place)).ok_or("no camera in the plan")?;
        let mut still_things = whole_between.clone();
        still_things.leave_things();
        let between = if fault == "things" { &still_things } else { &whole_between };
        let mut scene = Scene::default();
        eye.side.tables.clear();
        eye.take(&ram, &regs, &places);
        eye.side.settled = true;
        eye.world(&run.plan, &mut scene)?;
        if fault == "face" {
            widest(&mut scene);
        }
        let size = run.plan.dots.0 * run.plan.dots.1;
        let mut dots = vec![0u8; size];
        tables.draw(&scene, &run.plan, &mut dots);
        eye.take(&ram, &regs, &places);
        let mut loose = Scene::default();
        eye.world(&run.plan, &mut loose)?;
        if let Some(palette) = run.play.machine.palette() {
            let [ours, theirs] = [&scene, &loose].map(|scene| {
                let mut dots = vec![0u8; size];
                tables.draw(&exactly(scene), &run.plan, &mut dots);
                dots
            });
            own.push(strange(&ours, &theirs, &palette.colours(), run.plan.dots.0));
        }
        kept.push(Kept { ram, regs, places, scene, dots });
        if kept.len() > 3 {
            kept.remove(0);
        }
        let [first, real, last] = kept.as_slice() else { continue };
        let still = first.ram[..] == last.ram[..];
        if still || !between.fits(&first.ram, &real.ram) || !between.fits(&real.ram, &last.ram) {
            cut += 1;
            continue;
        }
        let mut set = Scene::default();
        eye.take(&last.ram, &last.regs, &last.places);
        between.set(&mut eye.side, &first.ram, &last.ram, 1.0);
        eye.side.tables.clear();
        eye.world(&run.plan, &mut set)?;
        let same = set.faces.len() == last.scene.faces.len() && set.faces.iter().zip(&last.scene.faces).all(|(a, b)| whole(a) == whole(b)) && set.lines.len() == last.scene.lines.len() && set.lines.iter().zip(&last.scene.lines).all(|(a, b)| (a.from, a.to) == (b.from, b.to));
        ends += !same as usize;
        if !same && ends <= 2 {
            println!("picture {seen}, at {} ms, set to the step itself: {} faces and {} lines, the step has {} and {}", run.play.clock(), set.faces.len(), set.lines.len(), last.scene.faces.len(), last.scene.lines.len());
        }
        let mut scene = Scene::default();
        let begun = Instant::now();
        eye.take(&last.ram, &last.regs, &last.places);
        moved += between.set(&mut eye.side, &first.ram, &last.ram, half);
        eye.world(&run.plan, &mut scene).map_err(|why| format!("picture {seen}, at {} ms, half-way: {why}", run.play.clock()))?;
        took += begun.elapsed().as_secs_f64() * 1000.0;
        let mut dots = vec![0u8; size];
        tables.draw(&scene, &run.plan, &mut dots);
        looked += 1;
        torn.look(&scene, &tables, seen, fault == "ring");
        for share in OTHER_SHARES {
            let mut other = Scene::default();
            eye.take(&last.ram, &last.regs, &last.places);
            between.set(&mut eye.side, &first.ram, &last.ram, share);
            eye.world(&run.plan, &mut other)?;
            tables.draw(&other, &run.plan, &mut vec![0u8; size]);
            torn.look(&other, &tables, seen, fault == "ring");
        }
        let mut both = [Scene::default(), Scene::default()];
        for (between, scene) in [&whole_between, &still_things].into_iter().zip(&mut both) {
            eye.take(&last.ram, &last.regs, &last.places);
            between.set(&mut eye.side, &first.ram, &last.ram, 0.5);
            eye.world(&run.plan, scene)?;
        }
        let three = [&first.scene, &real.scene, &last.scene];
        way(three, &scene, &both[0], None, &mut ways);
        way(three, &scene, &both[0], Some(&both[1]), &mut things);
        off += dots.iter().zip(&real.dots).filter(|(a, b)| a != b).count();
        off_steps += first.dots.iter().zip(&real.dots).filter(|(a, b)| a != b).count();
        if apart(&scene, &real.scene, &mut made) {
            alike += 1;
            apart(&first.scene, &real.scene, &mut steps);
        }
    }
    if looked == 0 {
        return Err("no three pictures in a row".into());
    }
    println!("{looked} pictures made half-way between two steps and laid on the real one ({cut} left out: standing still or a jump); {:.1} things moved along, {:.2} ms each; {}", moved as f64 / looked as f64, took / looked as f64, run.game.name);
    println!("dots unlike the real picture: {:.0} a picture; from one step to the next: {:.0}", off as f64 / looked as f64, off_steps as f64 / looked as f64);
    println!("corners, in the {alike} pictures with the same faces: half within {:.2} dots, 9 of 10 within {:.2}, 99 of 100 within {:.2}; from one step to the next: {:.2}, {:.2}, {:.2}", share(&mut made, 0.5), share(&mut made, 0.9), share(&mut made, 0.99), share(&mut steps, 0.5), share(&mut steps, 0.9), share(&mut steps, 0.99));
    let verdict = [judged("the world", &mut ways), judged("moving things", &mut things)];
    println!("set to the step itself, lists unlike its own: {ends}");
    let much = MUCH * (run.plan.dots.0 * (run.plan.ground_rows[1] + 1 - run.plan.ground_rows[0])) as f64;
    let many = own.iter().filter(|dots| **dots as f64 > much).count();
    println!("steps drawn by the exact numbers against the game's own: {:.1} dots of another colour a picture, {many} of {} pictures with more than {much:.0}", own.iter().sum::<usize>() as f64 / own.len().max(1) as f64, own.len());
    if many as f64 > MANY_STEPS * own.len() as f64 {
        return Err(format!("{many} steps look different when drawn by the exact numbers"));
    }
    let torn = torn.told();
    if ends > 0 {
        return Err(format!("{ends} pictures set to the step itself are not its own"));
    }
    if off_steps >= FEW_DOTS * looked && off >= off_steps {
        return Err("the pictures in between are no nearer to the real one than the step before it".into());
    }
    verdict.into_iter().chain([torn]).collect()
}

pub fn command(all: &[String]) -> i32 {
    let rest: Vec<String> = all.iter().enumerate().filter(|(at, _)| !matches!(at, 0 | 2)).map(|(_, word)| word.clone()).collect();
    let done = match all.get(2).map(String::as_str) {
        Some("list") => list(&rest),
        Some("between") => between(&rest),
        Some("live") => live(&rest),
        Some("twin") => twin(&rest),
        _ => {
            println!("usage: {HOW}\n{}\n{}", crate::twin::HOW, crate::trial::HOW);
            return 2;
        }
    };
    match done {
        Ok(()) => 0,
        Err(why) => {
            println!("FAILED: {why}");
            1
        }
    }
}
