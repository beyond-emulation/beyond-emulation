use super::clear::Switch;
use super::show::painted;
use super::{Live, NAME};
use crate::listen::reel_wanted;
use crate::plays::{Driver, Play};
use crate::screen::{Screen, LAST_ROW, MODE, PAGE};
use crate::shadow::{of_the_pointer, word};
use crate::sharp;
use crate::sound::Write;
use crate::stage::colours;
use crate::stated::Statement;
use game::{keep_picture, Args, Game};
use machine::{RAM, VIDEO};
use session::{Area, Event, Kind, Picture, Session, What};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

const DRAWN: &str = "picture@0/262144";
const RESTS: u64 = 30;
const SETTLED: u64 = 6;
const REFRESH: u32 = 3;
const USUAL_SPEED: u64 = 3000;
const MOST_TIMED: u64 = 100_000;

#[derive(Clone, Default)]
pub struct Wanted {
    pub on: bool,
    pub saves: Option<u64>,
    pub turns: Option<u64>,
    pub shots: Option<PathBuf>,
    pub sharp: bool,
    pub pace: Option<String>,
}

#[derive(Default)]
pub struct Report {
    pub frames: u64,
    pub graphics: u64,
    pub text: u64,
    pub unlike_dots: u64,
    pub late_dots: BTreeMap<String, (u64, u64)>,
    pub other_colours: (u64, u64, u64),
    pub unlike_colours: u64,
    pub first: String,
    pub spots: BTreeMap<(usize, usize), (u64, u64, String)>,
    pub settled: u64,
    pub unlike_pictures: u64,
    pub late_pictures: u64,
    pub first_picture: String,
    pub gaps: BTreeMap<(usize, usize), (u64, u64, String)>,
    pub saves: u64,
    pub inside: u64,
    pub nested: u64,
    pub turns: u64,
    pub off: (u64, u64, u64),
    pub samples: u64,
    pub machine_samples: u64,
    pub loud: u64,
    pub past: u64,
    pub widest: usize,
    pub rests: Vec<(u64, u64)>,
    pub keys: Vec<u64>,
    pub end: (u64, u64, u64),
    pub told: String,
    pub busy: Vec<String>,
    pub sharp: (u64, f64, f64),
    pub passed: Vec<u64>,
    pub calls: Vec<Vec<u64>>,
    pub force: Vec<u64>,
    pub slow: Vec<(u64, f64)>,
    pub seconds: f64,
    pub slowest: f64,
    pub said: Vec<Write>,
    pub heard: Vec<i16>,
}

struct Card {
    screen: Screen,
    mode: u8,
    page: usize,
    dots: Vec<u8>,
    colours: Vec<u8>,
    inks: [u8; 16],
}

impl Card {
    fn of(session: &Session) -> Card {
        let ram = session.machine.memory(RAM);
        let (screen, mode) = (Screen::of(ram[MODE], ram[LAST_ROW]), ram[MODE]);
        let page = word(ram, PAGE as u32) as usize;
        let dots = screen.page_dots(session.machine.memory(VIDEO), page);
        Card { screen, mode, page, dots, colours: colours(session), inks: session.machine.inks().unwrap_or_default() }
    }

    fn written_in(&self, at: usize, late: &HashMap<u32, Event>) -> Option<Event> {
        self.kept_at(at).find_map(|at| late.get(&at).copied())
    }

    fn is_in(&self, at: usize, touched: &HashMap<u32, u64>) -> bool {
        self.kept_at(at).any(|at| touched.contains_key(&at))
    }

    fn kept_at(&self, at: usize) -> impl Iterator<Item = u32> {
        let wide = self.screen.wide as usize;
        self.screen.kept_at(self.page, at % wide, at / wide).map(|at| at as u32)
    }

    fn has(&self, colours: &[u8], inks: &[u8; 16]) -> bool {
        self.colours == colours && self.screen.same_inks(inks, &self.inks)
    }

    fn painted(&self) -> Picture {
        painted(&self.screen, &self.dots, &self.colours, &self.inks)
    }
}

fn own_dots(session: &Session, screen: Screen) -> Option<Picture> {
    let (width, height, dots) = session.machine.picture();
    let (wide, high) = (screen.wide as usize, screen.high as usize);
    let (across, down) = (width / wide, height / high);
    if across == 0 || down == 0 || width % wide != 0 || height % high != 0 {
        return None;
    }
    let pixels = dots.chunks_exact(width).step_by(down).flat_map(|row| row.iter().step_by(across).copied()).collect();
    Some(Picture { width: wide, height: high, pixels })
}

fn spot(wide: usize, unlike: impl Iterator<Item = usize>) -> ((usize, usize), (usize, usize)) {
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for (x, y) in unlike.map(|at| (at % wide, at / wide)) {
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
    }
    ((right.saturating_sub(left), bottom.saturating_sub(top)), (left, top))
}

fn written_by_others(session: &mut Session) -> Result<HashMap<u32, Event>, String> {
    let mut late = HashMap::new();
    for event in session.guarded()?.into_iter().filter(|event| event.kind == Kind::Write && event.area == Area::Picture) {
        let is_ours = session.who(&event).is_some_and(|who| who.change.is_some());
        for at in event.at..event.at + event.bytes {
            if is_ours { late.remove(&at) } else { late.insert(at, event) };
        }
    }
    Ok(late)
}

fn writer(session: &Session, event: &Event) -> String {
    if of_the_pointer(session, event, false, false).is_some() {
        return "the mouse pointer's driver".to_string();
    }
    session.who(event).map_or_else(String::new, |who| match (&who.service, &who.place) {
        (Some(service), _) if service.hardware => service.to_string(),
        (Some(service), _) => format!("service {:02X}", service.number),
        (None, Some(place)) => place.to_string(),
        _ => who.to_string(),
    })
}

fn mix(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xCBF2_9CE4_8422_2325, |sum, &one| (sum ^ one as u64).wrapping_mul(0x100_0000_01B3))
}

pub fn live(game: &Game, play: &Play, statements: &Rc<Vec<Statement>>, wanted: &Wanted) -> Result<Report, String> {
    let mut session = play.open(game, true)?;
    let speed = session.machine.cycles().map_or(USUAL_SPEED, u64::from);
    let live = Live::of(game, statements.clone(), speed)?;
    let clear = live.clear().filter(|_| wanted.sharp);
    let paces = live.pace.switches();
    session.add(Box::new(live), false)?;
    if wanted.on {
        session.switch(NAME, true)?;
    }
    for faster in paces.into_iter().filter(|_| wanted.pace.is_some()) {
        session.add(Box::new(faster), false)?;
    }
    if let Some(name) = &wanted.pace {
        session.switch(name, true)?;
    }
    if let Some(clear) = clear {
        session.add(Box::new(Switch(clear)), false)?;
        session.switch(sharp::NAME, true)?;
    }
    session.watch(&statements.iter().map(|statement| statement.place.clone()).collect::<Vec<_>>())?;
    session.guard(Some(&What { kinds: "write".parse()?, only: vec![DRAWN.parse()?] }))?;
    let mut driver = Driver::new(play)?;
    let mut report = Report::default();
    let clock = Instant::now();
    let (mut before, mut since, mut shaded) = (Card::of(&session), 0, 0);
    let mut leaves = 0;
    let mut touched: HashMap<u32, u64> = HashMap::new();
    let mut ahead: Option<(Vec<u8>, [u8; 16], String)> = None;
    let mut given = 0;
    while driver.drive(&mut session)? {
        if driver.done.len() > given {
            given = driver.done.len();
            report.keys.push(session.now());
        }
        session.guarded()?;
        let started = Instant::now();
        session.advance()?;
        let took = started.elapsed().as_secs_f64() * 1000.0;
        report.slowest = report.slowest.max(took);
        report.slow.push((session.now(), took));
        report.frames += 1;
        report.calls.resize(statements.len(), Vec::new());
        for (calls, (_, count)) in report.calls.iter_mut().zip(session.passed()) {
            let room = (*count).min(MOST_TIMED) as usize;
            calls.resize(room.max(calls.len()), session.now());
        }
        let heard = session.sound().len();
        report.heard.extend(session.sound());
        report.samples += heard as u64;
        report.widest = report.widest.max(heard);
        let second = (session.now() / 1000) as usize;
        report.force.resize(report.force.len().max(second + 1), 0);
        report.force[second] += session.sound().iter().map(|&one| (one as i64 * one as i64) as u64).sum::<u64>();
        report.loud += session.sound().iter().any(|&one| one != 0) as u64;
        let machine = session.machine.sound();
        report.machine_samples += machine.len() as u64;
        report.past += machine.iter().any(|&one| Some(&one) != machine.first()) as u64;
        let late = written_by_others(&mut session)?;
        touched.retain(|_, frame| *frame + REFRESH as u64 > report.frames);
        touched.extend(late.keys().map(|&at| (at, report.frames)));
        let card = Card::of(&session);
        let (graphics, text) = (card.screen.is_picture(card.mode), card.screen.is_text());
        report.graphics += graphics as u64;
        report.text += text as u64;
        let is_on = session.switches().iter().any(|switch| switch.0 == NAME && switch.1);
        if let Some(live) = session.change::<Live>(NAME).filter(|_| is_on) {
            report.said.extend(live.said());
        }
        if !is_on {
            let is_untouched = session.is_untouched();
            leaves = if is_untouched { 0 } else { leaves + 1 };
            report.off = (report.off.0 + 1, report.off.1 + is_untouched as u64, report.off.2.max(leaves));
        }
        since = if card.screen == before.screen && card.dots == before.dots { since + 1 } else { 0 };
        if since == RESTS && (graphics || text) {
            let print = mix(&card.dots);
            if report.rests.last().map(|rest| rest.1) != Some(print) {
                report.rests.push((session.now() - RESTS * 10, print));
                if let Some(folder) = &wanted.shots {
                    let shown = session.dots();
                    keep_picture(&folder.join(format!("{:03}-{}.png", report.rests.len(), session.now())), &shown)?;
                }
            }
        }
        if let Some((colours, inks, told)) = ahead.take() {
            let is_there = card.has(&colours, &inks);
            report.other_colours.1 += is_there as u64;
            report.unlike_colours += !is_there as u64;
            if !is_there && report.first.is_empty() {
                report.first = told;
            }
        }
        let mut is_level = true;
        shaded = if card.colours == before.colours && card.inks == before.inks { shaded + 1 } else { 0 };
        let own = own_dots(&session, card.screen);
        if let Some(live) = session.change::<Live>(NAME).filter(|live| is_on && live.is_there() && (graphics || text)) {
            let (ours, shades, inks) = live.shown();
            let mut unlike = Vec::new();
            let mut behind: BTreeMap<u32, (Event, u64)> = BTreeMap::new();
            for at in (0..card.dots.len()).filter(|&at| ours.get(at) != Some(&card.dots[at])) {
                match card.written_in(at, &late) {
                    Some(event) => behind.entry(event.by).or_insert((event, 0)).1 += 1,
                    None => unlike.push(at),
                }
            }
            let mut by_writer: BTreeMap<String, u64> = BTreeMap::new();
            for (event, many) in behind.into_values() {
                *by_writer.entry(writer(&session, &event)).or_default() += many;
            }
            for (who, many) in by_writer {
                let one = report.late_dots.entry(who).or_default();
                *one = (one.0 + 1, one.1 + many);
            }
            let wrong = unlike.len();
            report.unlike_dots += (wrong > 0) as u64;
            if wrong > 0 {
                let (size, corner) = spot(card.screen.wide as usize, unlike.into_iter());
                let one = report.spots.entry(size).or_insert((0, session.now(), format!("{wrong} dots from {},{}", corner.0, corner.1)));
                one.0 += 1;
            }
            is_level = card.has(shades, &inks);
            if !is_level && before.has(shades, &inks) {
                report.other_colours.0 += 1;
            } else if !is_level && painted(&card.screen, &card.dots, shades, &inks).pixels == card.painted().pixels {
                report.other_colours.2 += 1;
            } else if !is_level {
                ahead = Some((shades.to_vec(), inks, format!("at {} ms {wrong} dots, colours unlike, {} deep", session.now(), live.depth())));
            }
            if wrong > 0 && report.first.is_empty() {
                report.first = format!("at {} ms {wrong} dots, {} deep", session.now(), live.depth());
            }
        }
        if wanted.sharp && is_on {
            let clock = Instant::now();
            let is_finer = session.finer() > 1;
            let took = clock.elapsed().as_secs_f64() * 1000.0;
            report.sharp = (report.sharp.0 + is_finer as u64, report.sharp.1 + took, report.sharp.2.max(took));
        }
        if is_on == wanted.on && graphics && is_level && since >= SETTLED && shaded >= SETTLED {
            let shown = if is_on { session.change::<Live>(NAME).and_then(|live| session::Change::picture(live)).map(|shown| shown.pixels.clone()) } else { Some(card.painted().pixels) };
            if let (Some(own), Some(shown)) = (own, shown) {
                report.settled += 1;
                let unlike = |at: usize| (own.pixels[at] ^ shown[at]) & 0xFF_FFFF != 0;
                let wrong = (0..shown.len()).filter(|&at| unlike(at)).count();
                let live = session.change::<Live>(NAME).filter(|_| is_on);
                let is_new = |at: usize| card.is_in(at, &touched) || live.is_some_and(|live| live.is_fresh(at, REFRESH));
                let late = wrong > 0 && (0..shown.len()).all(|at| !unlike(at) || is_new(at));
                report.late_pictures += late as u64;
                report.unlike_pictures += (wrong > 0 && !late) as u64;
                if wrong > 0 && !late {
                    let (size, corner) = spot(own.width, (0..shown.len()).filter(|&at| unlike(at)));
                    let is_memory = if shown == card.painted().pixels { "ours is the machine's memory" } else { "ours is NOT the machine's memory" };
                    report.gaps.entry(size).or_insert((0, session.now(), format!("{wrong} dots from {},{}, {is_memory}", corner.0, corner.1))).0 += 1;
                }
                if wrong > 0 && report.first_picture.is_empty() {
                    let at = (0..shown.len()).find(|&at| unlike(at)).unwrap_or(0);
                    report.first_picture = format!("at {} ms {wrong} dots, dot {at} of colour {}: {:06X} for {:06X}", session.now(), card.dots[at], shown[at] & 0xFF_FFFF, own.pixels[at] & 0xFF_FFFF);
                }
            }
        }
        before = card;
        if wanted.saves.is_some_and(|every| report.frames % every == 0) {
            let depth = session.change::<Live>(NAME).map_or(0, Live::depth);
            let moment = session.save()?;
            session.load(&moment)?;
            report.saves += 1;
            report.inside += (depth > 0) as u64;
            report.nested += (depth > 1) as u64;
        }
        if wanted.turns.is_some_and(|every| report.frames % every == 0) {
            session.switch(NAME, !is_on)?;
            report.turns += 1;
        }
    }
    let ram = session.machine.memory(RAM);
    let most = 0xA_0000.min(ram.len());
    if let Some((.., told)) = ahead {
        report.unlike_colours += 1;
        report.first = if report.first.is_empty() { told } else { report.first };
    }
    report.end = (session.now(), mix(&ram[0x500..most]), mix(&before.dots));
    report.told = session.told().join("; ");
    report.passed = session.passed().iter().map(|one| one.1).collect();
    report.busy = session.change::<Live>(NAME).map(Live::busiest).unwrap_or_default();
    report.slow.sort_by(|one, two| two.1.total_cmp(&one.1));
    report.seconds = clock.elapsed().as_secs_f64();
    Ok(report)
}

impl Report {
    fn keep_sound(&self, to: &Path) -> Result<(), String> {
        let mut out: Vec<u8> = (self.said.len() as u64).to_le_bytes().to_vec();
        for one in &self.said {
            out.extend(one.ms.to_le_bytes());
            out.extend(((one.cycle as u64) << 32 | (one.port as u64) << 8 | one.value as u64).to_le_bytes());
        }
        self.heard.iter().for_each(|one| out.extend(one.to_le_bytes()));
        std::fs::write(to, out).map_err(|e| format!("{}: {e}", to.display()))
    }

    pub fn tell(&self, name: &str) {
        println!("{name}: {} frames in {:.1} s, slowest frame {:.1} ms, {} in graphics; surface against the machine: dots unlike in {} frames, colours in {} {}", self.frames, self.seconds, self.slowest, self.graphics, self.unlike_dots, self.unlike_colours, self.first);
        let mut spots: Vec<_> = self.spots.iter().collect();
        spots.sort_by_key(|one| std::cmp::Reverse(one.0.0 * one.0.1));
        spots.iter().take(12).for_each(|((wide, high), (many, at, first))| println!("    unlike within {wide} x {high}: {many} frames, first at {at} ms, {first}"));
        if self.text > 0 {
            println!("  text: {} frames, judged the same way by their characters, attributes and inks", self.text);
        }
        println!("  picture shown against the machine's own when settled: {} frames, {} unlike, {} where every dot apart was drawn since the machine's last refresh {}", self.settled, self.unlike_pictures, self.late_pictures, self.first_picture);
        self.gaps.iter().rev().take(12).for_each(|((wide, high), (many, at, first))| println!("    unlike within {wide} x {high}: {many} frames, first at {at} ms, {first}"));
        println!("  sound: {} samples of {} of the machine, {} frames not silent, widest {}; the machine's own sound moves in {} frames", self.samples, self.machine_samples, self.loud, self.widest, self.past);
        if !self.late_dots.is_empty() {
            let who: Vec<String> = self.late_dots.iter().map(|(who, (frames, dots))| format!("{who} in {frames} frames, {dots} dots")).collect();
            println!("  left out, put on the old screen by others than our statements in the very frame, shown here a frame later: {}", who.join("; "));
        }
        if self.other_colours != (0, 0, 0) {
            println!("  left out, colours: {} frames others changed them in the very frame, {} frames the machine was still taking ours, {} frames no dot on the screen had such a colour", self.other_colours.0, self.other_colours.1, self.other_colours.2);
        }
        println!("  saves {}, inside a statement {}, inside a nested one {}, switched {} times", self.saves, self.inside, self.nested, self.turns);
        println!("  switched off in {} frames, in {} of them nothing of ours in the machine, longest leaving {} frames", self.off.0, self.off.1, self.off.2);
        println!("  {} screens at rest, end at {} ms, memory {:016X}, dots {:016X}", self.rests.len(), self.end.0, self.end.1, self.end.2);
        println!("  keys at {}", self.keys.iter().map(u64::to_string).collect::<Vec<_>>().join(" "));
        println!("  {}", self.told);
        if self.sharp.0 > 0 {
            println!("  sharp pictures in {} frames, {:.2} ms each, {:.2} ms at most", self.sharp.0, self.sharp.1 / self.sharp.0 as f64, self.sharp.2);
        }
        self.busy.iter().for_each(|one| println!("    {one}"));
        println!("    slowest frames: {}", self.slow.iter().take(10).map(|(at, took)| format!("{took:.0} ms at {at}")).collect::<Vec<_>>().join(", "));
        println!("    loudness by the second: {}", self.force.iter().map(|&one| format!("{:.0}", (one as f64 / 88_200.0).sqrt())).collect::<Vec<_>>().join(" "));
    }
}

fn against(statements: &[Statement], off: &Report, on: &Report) {
    println!("  routines entered, here and in the original:");
    for (statement, (off, on)) in statements.iter().zip(off.passed.iter().zip(&on.passed)).filter(|one| one.1.0 + one.1.1 > 0) {
        println!("    {} {}: {on} and {off}, {:.1} %", statement.place, statement.name, *on as f64 * 100.0 / (*off).max(1) as f64);
    }
    let mut paces = 0;
    println!("  routines called equally often: when their calls come here against the original, first, middle, last call, and the most any call is apart");
    for (statement, (off, on)) in statements.iter().zip(off.calls.iter().zip(&on.calls)).filter(|one| !one.1.0.is_empty() && one.1.0.len() == one.1.1.len()) {
        let apart: Vec<i64> = off.iter().zip(on).map(|(off, on)| *on as i64 - *off as i64).collect();
        let most = apart.iter().copied().max_by_key(|one| one.abs()).unwrap_or(0);
        println!("    {} {}: {} calls, {:+} {:+} {:+} ms, at most {most:+} ms", statement.place, statement.name, apart.len(), apart[0], apart[apart.len() / 2], apart[apart.len() - 1]);
        paces += 1;
    }
    println!("  {paces} routines were called equally often");
    let same = off.rests.iter().zip(&on.rests).take_while(|(off, on)| off.1 == on.1).count();
    let met = off.rests.iter().filter(|rest| on.rests.iter().any(|other| other.1 == rest.1)).count();
    let common: Vec<String> = off.rests.iter().filter_map(|rest| on.rests.iter().find(|other| other.1 == rest.1).map(|other| format!("{}{:+}", rest.0, other.0 as i64 - rest.0 as i64))).collect();
    println!("  common screens, when in the original and how much later here: {}", common.join(" "));
    println!("  against the original: {} screens at rest, {} here, the first {same} the same in order, {met} of the original's met here", off.rests.len(), on.rests.len());
    if let Some((off, on)) = off.rests.iter().zip(&on.rests).take(same).last() {
        println!("  the last of these came at {} ms, here at {} ms: {:.2} %", off.0, on.0, on.0 as f64 * 100.0 / off.0.max(1) as f64);
    }
    let keys = off.keys.len().min(on.keys.len());
    if keys > 0 {
        println!("  key {keys} was due at {} ms, here at {} ms: {:.2} %", off.keys[keys - 1], on.keys[keys - 1], on.keys[keys - 1] as f64 * 100.0 / off.keys[keys - 1].max(1) as f64);
    }
}

pub fn run(game: &Game, plays: &[Play], statements: &Rc<Vec<Statement>>, args: &Args) -> Result<bool, String> {
    let wanted = Wanted { on: !args.has("off"), saves: args.number("saves")?, turns: args.number("turns")?, shots: args.after("shots").map(PathBuf::from), sharp: args.has("sharp"), pace: args.after("pace").map(str::to_string) };
    let mut good = true;
    for play in plays {
        let on = live(game, play, statements, &wanted)?;
        on.tell(&play.name);
        if let Some(to) = reel_wanted() {
            on.keep_sound(&to)?;
        }
        good &= on.unlike_dots + on.unlike_colours + on.unlike_pictures == 0;
        if args.has("against") {
            let off = live(game, play, statements, &Wanted { on: false, shots: wanted.shots.as_ref().map(|folder| folder.join("off")), ..Wanted::default() })?;
            off.tell("the original");
            against(statements, &off, &on);
        }
        if args.has("twice") {
            let plain = live(game, play, statements, &Wanted { on: true, ..Wanted::default() })?;
            let same = plain.end == on.end;
            println!("  without saves and switches: end at {} ms, memory {:016X}, dots {:016X}: {}", plain.end.0, plain.end.1, plain.end.2, if same { "the same" } else { "NOT the same" });
            good &= same;
        }
    }
    Ok(good)
}
