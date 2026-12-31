use crate::page::{Page, Tab};
use chart::{Chart, Corner, Facing, Level, TOWN};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::RECT;

pub(crate) const SWITCH: &str = "PORTKIT_CHART";
const SAMPLE: &str = "sample";
const TELLS: Duration = Duration::from_secs(8);
const LEAST: i32 = 15;
pub(crate) const SIZES: [i32; 8] = [90, 100, 110, 125, 140, 160, 180, 200];
pub(crate) const USUAL: i32 = 100;

#[derive(Default)]
enum Source {
    #[default]
    Game,
    Sample,
    File(PathBuf, Option<SystemTime>),
}

#[derive(Default)]
pub(crate) struct Atlas {
    pub chart: Option<Arc<Chart>>,
    pub marked: Option<(i32, i32, i32)>,
    pub seeks: Option<u32>,
    pub sheet: Option<RECT>,
    pub told: Option<(String, Instant)>,
    pub caster: Option<usize>,
    from: Source,
    last: i32,
}

impl Atlas {
    pub(crate) fn open() -> Self {
        let from = match std::env::var_os(SWITCH) {
            None => Source::Game,
            Some(name) if name == SAMPLE => Source::Sample,
            Some(file) => Source::File(file.into(), None),
        };
        Self { from, ..Self::default() }
    }

    fn fresh(&mut self) -> Option<Arc<Chart>> {
        match &mut self.from {
            Source::Game => None,
            Source::Sample => self.chart.is_none().then(|| Arc::new(chart::sample())),
            Source::File(file, read) => {
                let written = std::fs::metadata(&*file).and_then(|about| about.modified()).ok();
                if written.is_none() || written == *read {
                    return None;
                }
                let text = std::fs::read_to_string(&*file).ok()?;
                *read = written;
                Chart::read(&text).map_err(|why| eprintln!("the chart {}: {why}", file.display())).ok().map(Arc::new)
            }
        }
    }
}

pub(crate) fn way(facing: Facing) -> &'static str {
    match facing {
        Facing::North => "north",
        Facing::East => "east",
        Facing::South => "south",
        Facing::West => "west",
    }
}

pub(crate) fn spot(origin: Corner, x: i32, y: i32) -> String {
    match origin {
        Corner::SouthWest => format!("{x} east, {y} north"),
        Corner::NorthWest => format!("{x}, {y}"),
    }
}

pub(crate) fn place(chart: &Chart, level: i32, x: i32, y: i32) -> String {
    if level == TOWN {
        return "Town".into();
    }
    let origin = chart.level(level).map_or(Corner::default(), |level| level.origin);
    format!("Level {level}, {}", spot(origin, x, y))
}

fn party_level(chart: &Chart) -> i32 {
    chart.place.as_ref().map_or(TOWN, |place| place.level)
}

fn shown(chart: &Chart, picked: Option<i32>, last: i32) -> i32 {
    let there = Some(party_level(chart)).filter(|&level| level != TOWN);
    let known = |level: &i32| chart.level(*level).is_some();
    let first = chart.levels.iter().map(|level| level.number).min();
    picked.filter(known).or(there).or(Some(last).filter(known)).or(first).unwrap_or(1)
}

impl Page {
    pub(crate) fn has_chart(&self) -> bool {
        self.atlas.chart.is_some() || self.is_charted
    }

    pub(crate) fn charts(&mut self) {
        self.stale |= self.atlas.told.take_if(|(_, at)| at.elapsed() > TELLS).is_some();
        let known = self.atlas.chart.clone();
        let fresh = if matches!(self.atlas.from, Source::Game) { self.guide.chart(known.as_ref()) } else { self.atlas.fresh() };
        let Some(chart) = fresh else { return };
        let (was, now) = (known.as_deref().map(party_level), party_level(&chart));
        if now != TOWN {
            self.atlas.last = now;
            if was.is_some_and(|was| was != now) {
                self.kept.level = None;
            }
        }
        if let Some(casting) = chart.casting.as_ref().filter(|_| known.is_none_or(|known| known.casting != chart.casting)) {
            self.atlas.caster = Some(casting.who);
        }
        self.atlas.chart = Some(chart);
        self.stale = true;
    }

    pub(crate) fn level_shown(&self) -> i32 {
        self.atlas.chart.as_ref().map_or(1, |chart| shown(chart, self.kept.level, self.atlas.last))
    }

    pub(crate) fn beyond(&self, is_down: bool) -> Option<i32> {
        let (chart, now) = (self.atlas.chart.as_ref()?, self.level_shown());
        let levels = chart.levels.iter().map(|level| level.number);
        if is_down { levels.filter(|&level| level > now).min() } else { levels.filter(|&level| level < now).max() }
    }

    pub(crate) fn heading(&self, level: Option<&Level>) -> String {
        let place = self.atlas.chart.as_ref().and_then(|chart| chart.place.as_ref());
        match place {
            None => "No party is in the maze".into(),
            Some(place) if place.level == TOWN => "The party is in town".into(),
            Some(place) if place.level != self.level_shown() => format!("The party is on level {}", place.level),
            Some(place) => format!("The party is at {}, facing {}", spot(level.map_or(Corner::default(), |level| level.origin), place.x, place.y), way(place.facing)),
        }
    }

    pub(crate) fn t(&self, of: i32) -> i32 {
        if self.has_chart() { (self.u(of) * self.kept.text / USUAL).max(self.u(LEAST)) } else { self.u(of) }
    }

    pub(crate) fn s(&self, of: i32) -> i32 {
        if self.has_chart() { self.u(of) * self.kept.text.max(USUAL) / USUAL } else { self.u(of) }
    }

    pub(crate) fn sized(&self, by: i32) -> Option<i32> {
        let now = SIZES.iter().position(|&size| size >= self.kept.text).unwrap_or(SIZES.len() - 1) as i32;
        usize::try_from(now + by).ok().and_then(|next| SIZES.get(next)).copied()
    }

    pub(crate) fn charted(&self) -> Vec<Tab> {
        let comes = |tab: Tab| !self.guide.runs() && self.kept.tab == Some(tab);
        let all: &[Tab] = if self.is_map { &[Tab::Map] } else { &[Tab::Map, Tab::Party, Tab::Journal, Tab::Spells] };
        all.iter().copied().filter(|&tab| self.has_chart() || comes(tab)).filter(|&tab| tab != Tab::Spells || !self.guide.spells.is_empty()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_level_shown_is_his_pick_then_the_party_then_the_last_one() {
        let mut chart = chart::sample();
        assert_eq!((shown(&chart, None, 0), shown(&chart, Some(2), 0), shown(&chart, Some(7), 0)), (1, 2, 1));
        chart.place.as_mut().unwrap().level = TOWN;
        assert_eq!((shown(&chart, None, 2), shown(&chart, None, 0)), (2, 1));
    }

    #[test]
    fn a_place_is_told_in_the_words_of_its_level() {
        let mut chart = chart::sample();
        assert_eq!((place(&chart, 1, 3, 9).as_str(), place(&chart, TOWN, 0, 0).as_str()), ("Level 1, 3 east, 9 north", "Town"));
        chart.levels[0].origin = Corner::NorthWest;
        assert_eq!(place(&chart, 1, 3, 9), "Level 1, 3, 9");
    }
}
