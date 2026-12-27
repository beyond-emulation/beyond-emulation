use crate::plays::Play;
use crate::shadow::{shadow, Asked, Told};
use crate::stated::Statement;
use game::{write, Game};

const FILE: &str = "voice/times.toml";
const IDLE: &str = "without_a_refresh";
const USUAL: (f64, f64) = (150.0, 1.5);
const WITHIN_A_REFRESH: u64 = 20;
const FRAME_WORD: &str = "m.waitFrame";
const MOST_AFTER_A_FRAME: f64 = 10.0;

#[derive(Clone, Copy)]
pub struct Cost {
    pub once: f64,
    pub each: f64,
    pub next_refresh: bool,
    pub idle: [f64; 2],
}

pub fn of(game: &Game, statements: &[Statement]) -> Result<Vec<Cost>, String> {
    let told = game.data(FILE)?.unwrap_or_default();
    let number = |value: &toml::Value| value.as_float().or_else(|| value.as_integer().map(|whole| whole as f64));
    let numbers = |line: &toml::Value| line.as_array().into_iter().flatten().filter_map(number).collect::<Vec<f64>>();
    statements
        .iter()
        .map(|statement| {
            let place = statement.place.to_string();
            let (once, each, next_refresh) = match told.get(&place).map(numbers).as_deref() {
                None => {
                    let (once, each) = statement.time.unwrap_or(USUAL);
                    (once, each, false)
                }
                Some(&[once, each, ref rest @ ..]) if once >= 0.0 && each >= 0.0 => (once, each, rest.first() == Some(&1.0)),
                _ => return Err(format!("{FILE}, {place}: write [cycles for a call, cycles for a dot]")),
            };
            let idle = match told.get(IDLE).and_then(|table| table.get(&place)).map(numbers).as_deref() {
                Some(&[still, changed]) => [still, changed],
                _ => [once; 2],
            };
            Ok(Cost { once, each, next_refresh, idle })
        })
        .collect()
}

fn mean(all: &[f64]) -> Option<f64> {
    (!all.is_empty()).then(|| all.iter().sum::<f64>() / all.len() as f64)
}

fn work(told: &Told, speed: u64) -> Option<(f64, f64)> {
    let mut others: u64 = told.broken.iter().map(|one| one.until - one.from).sum();
    for asked in &told.asks {
        match asked {
            Asked::Real { made, .. } => others += made.iter().map(|one| one.until - one.at).sum::<u64>(),
            Asked::Same(_) => return None,
        }
    }
    let whole = told.ends.checked_sub(told.begins).filter(|_| !told.lost && told.unseen.is_none() && told.ends != u64::MAX)?;
    Some((told.dots as f64, whole as f64 - others as f64 - told.waits * speed as f64))
}

fn line(points: &[(f64, f64)]) -> (f64, f64) {
    let many = points.len() as f64;
    let (sum_x, sum_y) = points.iter().fold((0.0, 0.0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
    let (mean_x, mean_y) = (sum_x / many, sum_y / many);
    let (wide, along) = points.iter().fold((0.0, 0.0), |sum, one| (sum.0 + (one.0 - mean_x).powi(2), sum.1 + (one.0 - mean_x) * (one.1 - mean_y)));
    if wide == 0.0 {
        return if mean_x > 0.0 { (0.0, mean_y.max(0.0) / mean_x) } else { (mean_y.max(0.0), 0.0) };
    }
    let each = along / wide;
    match (mean_y - each * mean_x, each) {
        (_, each) if each < 0.0 => (mean_y.max(0.0), 0.0),
        (once, _) if once < 0.0 => (0.0, mean_y.max(0.0) / mean_x),
        both => both,
    }
}

fn fitted(points: &[(f64, f64)], waits_for_the_screen: bool) -> (f64, f64) {
    if waits_for_the_screen {
        return (points.iter().map(|one| one.1).fold(MOST_AFTER_A_FRAME, f64::min).max(0.0), 0.0);
    }
    line(points)
}

fn waits_for_the_next(calls: &[(u64, u64)], speed: u64) -> bool {
    calls.windows(2).filter(|pair| pair[1].0.saturating_sub(pair[0].1) < speed / WITHIN_A_REFRESH).any(|pair| pair[1].1.saturating_sub(pair[1].0) > speed)
}

fn judge(statements: &[Statement], costs: &[Cost], points: &[Vec<(f64, f64)>], speed: u64) {
    let mut all: Vec<(f64, String)> = Vec::new();
    for ((statement, cost), points) in statements.iter().zip(costs).zip(points).filter(|one| !one.1.is_empty() && !one.0.0.text.contains(FRAME_WORD)) {
        let real: f64 = points.iter().map(|one| one.1).sum::<f64>() / speed as f64;
        let said: f64 = points.iter().map(|one| cost.once + cost.each * one.0).sum::<f64>() / speed as f64;
        let most = points.iter().map(|one| (cost.once + cost.each * one.0 - one.1) / speed as f64).fold(0.0, |most: f64, one| if one.abs() > most.abs() { one } else { most });
        all.push((said - real, format!("{} {}: {} calls, {real:.1} ms in the original, {:+.1} ms with the kept times, one call at most {most:+.1} ms", statement.place, statement.name, points.len(), said - real)));
    }
    all.sort_by(|one, two| two.0.abs().total_cmp(&one.0.abs()));
    all.iter().for_each(|one| println!("  {}", one.1));
}

pub fn fit(game: &Game, plays: &[Play], statements: &[Statement], only_judge: bool) -> Result<bool, String> {
    let mut points: Vec<Vec<(f64, f64)>> = vec![Vec::new(); statements.len()];
    let mut next = vec![false; statements.len()];
    let mut idle: Vec<[Vec<f64>; 2]> = vec![Default::default(); statements.len()];
    for play in plays {
        let trace = shadow(game, play, statements, None, None)?;
        for told in &trace.calls {
            let work = work(told, trace.speed);
            points[told.which].extend(work);
            if told.refreshes == 0 && statements[told.which].text.contains(FRAME_WORD) {
                idle[told.which][told.changed as usize].extend(work.map(|work| work.1));
            }
        }
        for which in (0..statements.len()).filter(|&which| statements[which].text.contains(FRAME_WORD)) {
            let calls: Vec<(u64, u64)> = trace.calls.iter().filter(|told| told.which == which && told.ends != u64::MAX).map(|told| (told.begins, told.ends)).collect();
            next[which] |= waits_for_the_next(&calls, trace.speed);
        }
        println!("{}: {} calls", play.name, trace.calls.len());
        if only_judge {
            judge(statements, &of(game, statements)?, &points, trace.speed);
            points.iter_mut().for_each(Vec::clear);
        }
    }
    if only_judge {
        return Ok(true);
    }
    let kept = game.data(FILE)?.unwrap_or_default();
    let before = of(game, statements)?;
    let mut idles = String::new();
    for ((statement, idle), before) in statements.iter().zip(&idle).zip(&before) {
        let place = statement.place.to_string();
        let is_kept = kept.get(IDLE).is_some_and(|table| table.get(&place).is_some());
        let met = idle.each_ref().map(|calls| mean(calls));
        if let Some([still, changed]) = met[0].or(met[1]).map(|one| met.map(|met| met.unwrap_or(one))).or(is_kept.then_some(before.idle)) {
            println!("{place} {}: a call that does not wait for the refresh takes {still:.1} cycles when it changes nothing, else {changed:.1}", statement.name);
            idles += &format!("\"{place}\" = [{still:.1}, {changed:.1}]\n");
        }
    }
    let mut text = String::new();
    for ((statement, points), next) in statements.iter().zip(&points).zip(next) {
        let line = |once: f64, each: f64, next: bool| format!("\"{}\" = [{once:.1}, {each:.4}{}]\n", statement.place, if next { ", 1" } else { "" });
        if points.is_empty() {
            let has_line = kept.get(&statement.place.to_string()).is_some();
            println!("{} {}: no call in these pieces, {}", statement.place, statement.name, if has_line { "its line stays".to_string() } else { format!("it has {USUAL:?}") });
            if has_line {
                let cost = of(game, std::slice::from_ref(statement))?[0];
                text += &line(cost.once, cost.each, cost.next_refresh);
            }
            continue;
        }
        let (once, each) = fitted(points, statement.text.contains(FRAME_WORD));
        let sum: f64 = points.iter().map(|one| one.1).sum();
        let said: f64 = points.iter().map(|one| once + each * one.0).sum();
        println!("{} {}: {} calls, {once:.1} cycles a call and {each:.3} a dot; all together {said:.0} for {sum:.0}, {:+.1} %", statement.place, statement.name, points.len(), (said / sum.max(1.0) - 1.0) * 100.0);
        if next {
            println!("  a call during a screen refresh waits for the next one");
        }
        text += &line(once, each, next);
    }
    if !idles.is_empty() {
        text += &format!("\n[{IDLE}]\n{idles}");
    }
    write(&game.path(FILE), text.as_bytes())?;
    Ok(true)
}
