use crate::lab::record_file;
use crate::record::Record;
use game::{Args, Game};
use std::collections::HashMap;

const MOST_VALUES: usize = 64;
const FEWEST_MOVES: usize = 10;
const MOST_CANDIDATES: usize = 120;
const FEWEST_RETURNS: u32 = 3;
const FAILS_IN: u32 = 10;
const FEWEST_WAITS: usize = 5;
const FARTHEST: i64 = 64;
const LONGEST_MOVE: i64 = 8;
const FEWEST_SLID: u32 = 20;
const FAILS_IN_TEXT: &str = "nine in ten";

struct Candidate {
    at: u32,
    bytes: usize,
    shift: u32,
    cell: usize,
    whole: Vec<u32>,
    values: Vec<u32>,
    moves: usize,
}

struct Slide {
    who: usize,
    by: i64,
    slid: u32,
    chance: u32,
    changed: u32,
    moves: Vec<i64>,
}

struct Memory {
    width: usize,
    rows: Vec<u8>,
    counts: Vec<u16>,
}

struct Found {
    who: Vec<usize>,
    cells: Vec<usize>,
    returns: u64,
    moves: usize,
}

fn distinct(values: &[u32]) -> usize {
    let mut all = values.to_vec();
    all.sort_unstable();
    all.dedup();
    all.len()
}

fn moves(values: impl Iterator<Item = u64>) -> usize {
    let all: Vec<u64> = values.collect();
    all.windows(2).filter(|pair| pair[0] != pair[1]).count()
}

fn came_back(keys: &[u64], memory: &Memory) -> (Vec<u32>, Vec<u32>) {
    let width = memory.width;
    let (mut agree, mut clash) = (vec![0u32; width], vec![0u32; width]);
    let mut last: HashMap<u64, usize> = HashMap::new();
    for (now, key) in keys.iter().enumerate() {
        if let Some(&then) = last.get(key) {
            let (was, is) = (&memory.rows[then * width..][..width], &memory.rows[now * width..][..width]);
            let (before, after) = (&memory.counts[then * width..][..width], &memory.counts[now * width..][..width]);
            for cell in 0..width {
                if was[cell] != is[cell] {
                    clash[cell] += 1;
                } else if before[cell] != after[cell] {
                    agree[cell] += 1;
                }
            }
        }
        last.insert(*key, now);
    }
    (agree, clash)
}

fn unit_moves(whole: &[u32]) -> Vec<i64> {
    let moves: Vec<i64> = whole.windows(2).map(|pair| pair[1] as i64 - pair[0] as i64).collect();
    let mut unit = 0i64;
    for one in &moves {
        let (mut a, mut b) = (unit, one.abs());
        while b != 0 {
            (a, b) = (b, a % b);
        }
        unit = a;
    }
    moves.iter().map(|one| if unit == 0 { 0 } else { one / unit }).map(|one| if one.abs() > LONGEST_MOVE { 0 } else { one }).collect()
}

struct Tape {
    column: Vec<u32>,
    width: usize,
    rows: Vec<u8>,
    first: Vec<u8>,
}

impl Tape {
    fn of(record: &Record) -> Tape {
        let mut column = vec![u32::MAX; record.first.len()];
        let mut width = 0;
        for (at, _) in record.steps.iter().flat_map(|step| &step.changes) {
            if let Some(slot) = column.get_mut(*at as usize).filter(|slot| **slot == u32::MAX) {
                *slot = width as u32;
                width += 1;
            }
        }
        let mut row = vec![0u8; width];
        for (at, slot) in column.iter().enumerate().filter(|one| *one.1 != u32::MAX) {
            row[*slot as usize] = record.first[at];
        }
        let mut rows = row.clone();
        for step in &record.steps {
            for (at, value) in &step.changes {
                if let Some(slot) = column.get(*at as usize) {
                    row[*slot as usize] = *value;
                }
            }
            rows.extend(&row);
        }
        Tape { column, width, rows, first: record.first.clone() }
    }

    fn held(&self, after: usize, at: i64) -> Option<u8> {
        let slot = *self.column.get(usize::try_from(at).ok()?)?;
        Some(if slot == u32::MAX { self.first[at as usize] } else { self.rows[after * self.width + slot as usize] })
    }
}

struct Event {
    slot: usize,
    at: i64,
    new: u8,
    before: usize,
    moved: i64,
}

fn events(record: &Record, tape: &Tape, moves: &[i64]) -> (Vec<Event>, Vec<u16>) {
    let mut all = Vec::new();
    let mut tries = vec![0u16; tape.width];
    for (number, step) in record.steps.iter().enumerate().filter(|step| moves[step.0] != 0) {
        for (at, new) in step.changes.iter().filter(|one| record.carried.contains(&one.0)) {
            let slot = tape.column[*at as usize] as usize;
            tries[slot] += 1;
            all.push(Event { slot, at: *at as i64, new: *new, before: number, moved: moves[number] });
        }
    }
    (all, tries)
}

fn slid(tape: &Tape, events: &[Event], tries: &[u16], by: i64) -> Vec<usize> {
    let mut hits = vec![0u16; tape.width];
    for one in events {
        if tape.held(one.before, one.at + by * one.moved) == Some(one.new) {
            hits[one.slot] += 1;
        }
    }
    (0..tape.width).filter(|&slot| tries[slot] as u32 >= FEWEST_RETURNS && hits[slot] as u32 * FAILS_IN >= tries[slot] as u32 * (FAILS_IN - 1)).collect()
}

fn slid_cells(record: &Record, tape: &Tape, moves: &[i64], by: i64) -> Vec<u32> {
    let (events, tries) = events(record, tape, moves);
    let slots: std::collections::HashSet<usize> = slid(tape, &events, &tries, by).into_iter().collect();
    let mut cells: Vec<u32> = (0..tape.column.len() as u32).filter(|&at| tape.column[at as usize] != u32::MAX && slots.contains(&(tape.column[at as usize] as usize))).collect();
    cells.sort_unstable();
    cells
}

fn slides(record: &Record, tape: &Tape, candidates: &[Candidate]) -> Vec<Slide> {
    let far: Vec<i64> = (1..=FARTHEST).flat_map(|by| [by, -by]).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let who: Vec<usize> = (0..candidates.len()).collect();
    let far = &far;
    let mut all: Vec<Slide> = std::thread::scope(|scope| {
        let jobs: Vec<_> = who
            .chunks(who.len().div_ceil(threads).max(1))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|&who| {
                            let moves = unit_moves(&candidates[who].whole);
                            let (events, tries) = events(record, tape, &moves);
                            let counts: Vec<u32> = far.iter().map(|&by| slid(tape, &events, &tries, by).len() as u32).collect();
                            let which = (0..far.len()).max_by_key(|&which| (counts[which], std::cmp::Reverse(which))).unwrap_or(0);
                            let mut sorted = counts.clone();
                            sorted.sort_unstable();
                            Slide { who, by: far[which], slid: counts[which], chance: sorted[sorted.len() / 2], changed: tries.iter().filter(|&&tried| tried as u32 >= FEWEST_RETURNS).count() as u32, moves }
                        })
                        .collect::<Vec<Slide>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    });
    all.sort_by_key(|one| (std::cmp::Reverse(one.slid.saturating_sub(one.chance)), one.who));
    all
}

fn judge(who: &[usize], candidates: &[Candidate], memory: &Memory) -> Option<Found> {
    let steps = candidates[who[0]].values.len();
    let keys: Vec<u64> = (0..steps).map(|step| who.iter().fold(0u64, |key, &one| key << 32 | candidates[one].values[step] as u64)).collect();
    let moved = moves(keys.iter().copied());
    if moved < FEWEST_MOVES {
        return None;
    }
    let (agree, clash) = came_back(&keys, memory);
    let own = |cell: usize| who.iter().any(|&one| (candidates[one].cell..candidates[one].cell + candidates[one].bytes).contains(&cell));
    let cells: Vec<usize> = (0..memory.width).filter(|&cell| !own(cell) && agree[cell] >= FEWEST_RETURNS && clash[cell] * (FAILS_IN - 1) <= agree[cell]).collect();
    let returns = cells.iter().map(|&cell| agree[cell] as u64).sum();
    Some(Found { who: who.to_vec(), cells, returns, moves: moved })
}

fn best(mut all: Vec<Found>) -> Vec<Found> {
    all.sort_by(|a, b| (b.cells.len(), b.returns).cmp(&(a.cells.len(), a.returns)).then(a.who.cmp(&b.who)));
    all
}

pub fn position(game: &Game, args: &Args) -> Result<(), String> {
    let record = Record::read(&record_file(game, args.need(1, "the name of the record")?))?;
    let top = args.number("top")?.unwrap_or(5) as usize;
    let started = std::time::Instant::now();
    let mut times: HashMap<u32, u32> = HashMap::new();
    for step in &record.steps {
        for (at, _) in &step.changes {
            if record.carried.contains(at) {
                *times.entry(*at).or_default() += 1;
            }
        }
    }
    let mut cells: Vec<u32> = times.iter().filter(|one| *one.1 >= 2).map(|one| *one.0).collect();
    cells.sort_unstable();
    let index: HashMap<u32, usize> = cells.iter().enumerate().map(|(cell, &at)| (at, cell)).collect();
    let width = cells.len();
    let mut memory = Memory { width, rows: Vec::new(), counts: Vec::new() };
    let mut row: Vec<u8> = cells.iter().map(|&at| record.first.get(at as usize).copied().unwrap_or(0)).collect();
    let mut count = vec![0u16; width];
    memory.rows.extend(&row);
    memory.counts.extend(&count);
    for step in &record.steps {
        for (at, value) in &step.changes {
            if let Some(&cell) = index.get(at) {
                row[cell] = *value;
                count[cell] = count[cell].wrapping_add(1);
            }
        }
        memory.rows.extend(&row);
        memory.counts.extend(&count);
    }
    let steps = record.steps.len() + 1;
    let series = |cell: usize, bytes: usize| -> Vec<u32> { (0..steps).map(|step| (0..bytes).map(|byte| (memory.rows[step * width + cell + byte] as u32) << (8 * byte)).sum()).collect() };
    let waits: Vec<usize> = record.steps.iter().enumerate().filter(|step| step.1.key == "-").map(|step| step.0 + 1).collect();
    let by_itself = |values: &[u32]| waits.len() >= FEWEST_WAITS && waits.iter().filter(|&&step| values[step] != values[step - 1]).count() * FAILS_IN as usize > waits.len();
    let mut driven = 0;
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut cell = 0;
    while cell < width {
        let mut end = cell;
        while end + 1 < width && cells[end + 1] == cells[end] + 1 {
            end += 1;
        }
        let run = end - cell + 1;
        if run <= 2 {
            let mut tries: Vec<(usize, usize)> = (cell..=end).map(|one| (one, 1)).collect();
            if run == 2 {
                tries.push((cell, 2));
            }
            for (cell, bytes) in tries {
                let whole = series(cell, bytes);
                let Some(shift) = (0..16).find(|shift| distinct(&whole.iter().map(|value| value >> shift).collect::<Vec<_>>()) <= MOST_VALUES) else { continue };
                let values: Vec<u32> = whole.iter().map(|value| value >> shift).collect();
                let moved = moves(values.iter().map(|&value| value as u64));
                if distinct(&values) >= 3 && moved >= FEWEST_MOVES && by_itself(&values) {
                    driven += 1;
                } else if distinct(&values) >= 3 && moved >= FEWEST_MOVES {
                    candidates.push(Candidate { at: cells[cell], bytes, shift, cell, whole, values, moves: moved });
                }
            }
        }
        cell = end + 1;
    }
    let found = candidates.len();
    candidates.sort_by(|a, b| b.moves.cmp(&a.moves).then(a.at.cmp(&b.at)));
    candidates.truncate(MOST_CANDIDATES);
    candidates.sort_by_key(|one| (one.at, one.bytes));
    let mut wanted: Vec<Vec<usize>> = (0..candidates.len()).map(|one| vec![one]).collect();
    let alone = wanted.len();
    for first in 0..candidates.len() {
        for second in first + 1..candidates.len() {
            let (a, b) = (&candidates[first], &candidates[second]);
            if a.cell + a.bytes <= b.cell || b.cell + b.bytes <= a.cell {
                wanted.push(vec![first, second]);
            }
        }
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let share = wanted.len().div_ceil(threads).max(1);
    let (candidates, memory) = (&candidates, &memory);
    let all: Vec<Found> = std::thread::scope(|scope| {
        let jobs: Vec<_> = wanted.chunks(share).map(|part| scope.spawn(move || part.iter().filter_map(|who| judge(who, candidates, memory)).collect::<Vec<Found>>())).collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    });
    let (singles, pairs): (Vec<Found>, Vec<Found>) = all.into_iter().partition(|one| one.who.len() == 1);
    let (singles, pairs) = (best(singles), best(pairs));
    let told = |one: &Candidate| format!("{}{}{}", record.place(one.at), if one.bytes == 2 { " (2 bytes)" } else { "" }, if one.shift > 0 { format!(" in steps of {}", 1u32 << one.shift) } else { String::new() });
    let line = |one: &Found| format!("{}: {} cells come back with it ({} returns), it moved {} times", one.who.iter().map(|&who| told(&candidates[who])).collect::<Vec<_>>().join(" and "), one.cells.len(), one.returns, one.moves);
    println!("{}: {} steps, {} remembered bytes that changed at least twice", record.name, record.steps.len(), width);
    println!("a value could be a coordinate if it stands alone or as a pair of bytes, takes 3 to {MOST_VALUES} values (a value with more is taken in coarser steps) and moved at least {FEWEST_MOVES} times, and does not move by itself (in more than one of {FAILS_IN} of the {} steps without a key; {driven} values did and are left out{}): {found} such values{}; {alone} alone and {} pairs tried in {:.1} s", waits.len(), if waits.len() < FEWEST_WAITS { ", too few such steps to tell" } else { "" }, if found > candidates.len() { format!(", the {} that moved most kept", candidates.len()) } else { String::new() }, wanted.len() - alone, started.elapsed().as_secs_f64());
    let tape = Tape::of(&record);
    let slides = slides(&record, &tape, candidates);
    let spans = |cells: &[u32]| -> Vec<(usize, u32, u32)> {
        let mut runs: Vec<(usize, u32, u32)> = Vec::new();
        for &at in cells {
            match runs.last_mut() {
                Some(run) if at <= run.2 + 32 => {
                    run.0 += 1;
                    run.2 = at;
                }
                _ => runs.push((1, at, at)),
            }
        }
        runs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        runs
    };
    println!("a window over a fixed world: a byte slides with a value if, at {FAILS_IN_TEXT} of the value's moves at which the byte changed (at least {FEWEST_RETURNS}), it took what the byte a fixed distance away held before; every distance up to {FARTHEST} bytes either way tried, chance is what the middle distance gives");
    for one in slides.iter().take(top) {
        println!("  {}: in {} moves, {} of the {} bytes that changed often enough slid, each taking what the byte {} {} held (chance {})", told(&candidates[one.who]), one.moves.iter().filter(|&&moved| moved != 0).count(), one.slid, one.changed, one.by.abs(), if one.by > 0 { "further on" } else { "before" }, one.chance);
    }
    let holds = |one: &Slide| one.slid - one.chance >= FEWEST_SLID && one.slid >= one.chance * 2;
    let together = |one: &Slide, other: &Slide| one.moves.iter().zip(&other.moves).filter(|both| *both.0 != 0 && *both.1 != 0).count();
    if let Some(first) = slides.first().filter(|one| holds(one)) {
        let whole = slid_cells(&record, &tape, &first.moves, first.by);
        let shared = |other: &Slide| {
            let cells = slid_cells(&record, &tape, &other.moves, other.by);
            cells.iter().filter(|at| whole.binary_search(at).is_ok()).count() * 2 >= cells.len().min(whole.len())
        };
        let window = spans(&whole);
        let (from, to) = window.first().map_or((0, 0), |run| (run.1, run.2));
        let mut said = vec![format!("{} (slides it {} bytes a step)", told(&candidates[first.who]), first.by.abs())];
        let mut copies = Vec::new();
        let mut second = false;
        for other in slides.iter().skip(1).filter(|one| holds(one)) {
            if other.moves == first.moves {
                copies.push(told(&candidates[other.who]));
            } else if !second && (other.slid - other.chance) * 4 >= first.slid - first.chance && together(first, other) * 2 < other.moves.iter().filter(|&&moved| moved != 0).count() && other.by.abs() != first.by.abs() && shared(other) {
                said.push(format!("{} (slides it {} bytes a step)", told(&candidates[other.who]), other.by.abs()));
                second = true;
            }
        }
        println!("the position: {}; the window: {} bytes seen sliding between {} and {}, {} bytes in all", said.join(" and "), window.first().map_or(0, |run| run.0), record.place(from), record.place(to), window.iter().map(|run| run.0).sum::<usize>());
        if !copies.is_empty() {
            println!("moving exactly like the first: {}", copies.join(", "));
        }
        return Ok(());
    }
    println!("no value slides memory like a window in this play; what follows is weaker: which values bring memory back when they come back");
    println!("a cell comes back with a value if, when the value returned after the cell had changed, the cell held its earlier content at least {FEWEST_RETURNS} times, and held something else at most once in {FAILS_IN}");
    println!("pairs:");
    for one in pairs.iter().take(top) {
        println!("  {}", line(one));
    }
    println!("one value alone:");
    for one in singles.iter().take(top) {
        println!("  {}", line(one));
    }
    let winner = match (pairs.first(), singles.first()) {
        (Some(pair), Some(single)) if pair.cells.len() >= 2 * single.cells.len().max(1) => Some(pair),
        (_, Some(single)) if !single.cells.is_empty() => Some(single),
        (Some(pair), _) if !pair.cells.is_empty() => Some(pair),
        _ => None,
    };
    let Some(winner) = winner else {
        println!("no value brings memory back with it: this play shows no position");
        return Ok(());
    };
    println!("brings the most back ({}): {}", if winner.who.len() == 2 { "a pair: at least twice as much as any value alone" } else { "one value: no pair brings back twice as much" }, winner.who.iter().map(|&who| told(&candidates[who])).collect::<Vec<_>>().join(" and "));
    let mut runs: Vec<(usize, u32, u32)> = Vec::new();
    for &cell in &winner.cells {
        match runs.last_mut() {
            Some(run) if cells[cell] <= run.2 + 4 => {
                run.0 += 1;
                run.2 = cells[cell];
            }
            _ => runs.push((1, cells[cell], cells[cell])),
        }
    }
    runs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    println!("what comes back with it, largest first: {}", runs.iter().take(8).map(|run| format!("{} cells at {} to {}", run.0, record.place(run.1), record.place(run.2))).collect::<Vec<_>>().join("; "));
    Ok(())
}
