use crate::alter::Finder;
use crate::calls::Bank;
use crate::capture::{Capture, Wanted};
use crate::cpu::{Border, Code};
use crate::oncore;
use crate::plays::Play;
use crate::sheet;
use game::{read, write, Game};
use machine::sha256;
use session::{Moment, Place};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const JUDGE: [&str; 9] = [
    include_str!("judge.rs"),
    include_str!("calls.rs"),
    include_str!("cpu.rs"),
    include_str!("alter.rs"),
    include_str!("capture.rs"),
    include_str!("oncore.rs"),
    include_str!("mill.rs"),
    include_str!("plant.rs"),
    include_str!("accept.rs"),
];
const SECONDS: f64 = 6.0;
const MOST: usize = 600;
const HUNT: f64 = 0.4;
const ROUNDS: usize = 2;

pub struct Ready {
    pub bank: Bank,
    pub start: Moment,
}

pub fn print() -> String {
    let whole: Vec<u8> = JUDGE.iter().flat_map(|text| text.bytes().filter(|&byte| byte != b'\r')).collect();
    sha256::hex(&whole)[..16].to_string()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

pub fn file(game: &Game, place: &Place, end: &str) -> PathBuf {
    game.out.join("rewrite").join(format!("{place}.{end}"))
}

pub fn keep(game: &Game, bank: &Bank) -> Result<(), String> {
    write(&file(game, &bank.place, "calls"), &bank.to_bytes())
}

pub fn ready(game: &Game, place: &Place) -> Result<Option<Ready>, String> {
    let path = file(game, place, "calls");
    if !path.is_file() {
        return Ok(None);
    }
    let bank = Bank::from_bytes(&read(&path)?)?;
    let start = Moment::from_bytes(&read(&file(game, place, "moment"))?)?;
    Ok(Some(Ready { bank, start }))
}

pub fn untested(bank: &Bank, finder: &Finder) -> Vec<u32> {
    let border = |at: &u32| finder.body.as_ref().and_then(|body| body.lines.get(at)?.border);
    bank.body.iter().copied().filter(|at| border(at).is_some_and(|border| border != Border::Return) && bank.sites.get(at).is_none_or(|site| site.asked == 0)).collect()
}

pub fn prepare(game: &Game, place: &Place, plays: &[Play]) -> Result<bool, String> {
    let path = file(game, place, "calls");
    let started = path.is_file().then(|| Bank::began(&read(&path).ok()?)).flatten().unwrap_or_else(now);
    let mut wanted = vec![Wanted::new(Bank::new(place.clone(), &print()))];
    for play in plays {
        let clock = Instant::now();
        let (mut session, script, ms) = play.open(game)?;
        let from = session.now();
        Capture::new(&mut session, &mut wanted, &play.name)?.play(script, ms)?;
        let seconds = (session.now() - from) / 1000;
        println!("{}: {seconds} s of play in {:.1} s", play.name, clock.elapsed().as_secs_f64());
        wanted[0].bank.seconds += seconds;
        wanted[0].bank.plays.push(play.name.clone());
    }
    wanted[0].bank.started = started;
    settle(game, &mut wanted[0])
}

fn settle(game: &Game, one: &mut Wanted) -> Result<bool, String> {
    let clock = Instant::now();
    let bank = &mut one.bank;
    println!("{}: called {} times, {} calls kept", bank.place, bank.seen, bank.captured.len());
    bank.notes.iter().for_each(|(text, count)| println!("  {count} x {text}"));
    let Some(start) = one.first.as_ref().filter(|_| !bank.captured.is_empty()) else {
        println!("  never called whole in these plays: there is nothing to judge it by, it stays untested");
        return Ok(false);
    };
    let seed = sha256::hex(bank.place.to_string().as_bytes()).bytes().fold(0u64, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte as u64));
    let mut finder = Finder::new(bank, Code::new(Vec::new()), seed);
    finder.settle(bank);
    let mut session = game.load(start)?;
    let mut more = finder.find(bank, SECONDS, MOST);
    let (mut refused, mut strength) = (0, (0, Vec::new()));
    for round in 0..=ROUNDS {
        let (good, bad) = oncore::confirm(&mut session, start, bank, std::mem::take(&mut more))?;
        refused += bad.len();
        bad.iter().take(2).for_each(|why| println!("    dropped, the core does not confirm it: {why}"));
        bank.altered.extend(good);
        finder.settle(bank);
        strength = finder.strength(bank);
        if round == ROUNDS || strength.1.is_empty() {
            break;
        }
        more = finder.sharpen(bank, &strength.1, HUNT);
    }
    drop(session);
    bank.reached = finder.reached.iter().copied().collect();
    let (planted, missed) = strength;
    println!("  {} instructions, {} of them reached; {} altered calls confirmed on the core, {refused} dropped", bank.body.len(), bank.body.iter().filter(|at| finder.reached_at(bank, **at)).count(), bank.altered.len());
    println!("  faults planted in the original: {} of {planted} caught{}", planted - missed.len(), missed.iter().take(8).map(|fault| format!("; not {}", fault.what)).collect::<String>());
    let lost = untested(bank, &finder);
    println!("  services: {} places asked in play, {} never", bank.sites.values().filter(|site| site.asked > 0 && site.border != Border::Return).count(), lost.len());
    keep(game, bank)?;
    write(&file(game, &bank.place, "moment"), &start.to_bytes())?;
    write(&file(game, &bank.place, "sheet.md"), sheet::sheet(bank, &finder).as_bytes())?;
    let name = format!("{}_{:x}", bank.place.part.to_ascii_lowercase(), bank.place.at);
    write(&file(game, &bank.place, "skeleton.rw"), sheet::skeleton(bank, &finder, &name).as_bytes())?;
    println!("  frozen in {:.0} s; sheet {}", clock.elapsed().as_secs_f64(), file(game, &bank.place, "sheet.md").display());
    println!("  write the routine into {} from the skeleton beside the sheet, then give the same command again", game.path(&format!("rewrite/{name}.rw")).display());
    Ok(true)
}
