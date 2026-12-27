use std::collections::HashMap;
use std::sync::Arc;

const RUN: usize = 8;
const MOST_KNOWN: usize = 20_000;
const LEAST_EQUAL: (usize, usize) = (1, 5);
const LEAST_BUSY: usize = 200;

type Size = (usize, usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    pub piece: usize,
    pub x: usize,
    pub y: usize,
}

pub struct Whole {
    pub piece: usize,
    pub size: Size,
    pub dots: Vec<u8>,
}

#[derive(Default, Clone)]
pub struct Parts {
    pub all: Arc<Vec<Whole>>,
    lately: Vec<usize>,
    known: HashMap<u64, Option<(usize, usize, usize)>>,
}

impl Whole {
    fn has(&self, (x, y): (usize, usize), (w, h): Size, px: &[u8]) -> bool {
        let (wide, high) = self.size;
        x + w <= wide && y + h <= high && px.chunks_exact(w).enumerate().all(|(row, line)| self.dots[(y + row) * wide + x..][..w] == *line)
    }

    fn place_of(&self, (w, h): Size, px: &[u8], (left, top): (usize, usize)) -> Option<(usize, usize)> {
        let (wide, high) = self.size;
        if w > wide || h > high {
            return None;
        }
        let many = RUN.min(w - left);
        let own = &px[top * w + left..][..many];
        (0..=high - h).find_map(|y| {
            let line = &self.dots[(y + top) * wide + left..][..wide - w + many];
            line.windows(many).enumerate().find_map(|(x, run)| (run == own && self.has((x, y), (w, h), px)).then_some((x, y)))
        })
    }
}

fn busiest((w, h): Size, px: &[u8]) -> Option<(usize, usize)> {
    let many = RUN.min(w);
    let turns = |at: usize| {
        let run = &px[at..at + many];
        let below = if at + w < px.len() { (run != &px[at + w..at + w + many]) as usize } else { 0 };
        run.windows(2).filter(|two| two[0] != two[1]).count() * 2 + below
    };
    let places = (0..h).flat_map(|y| (0..=w - many).step_by(many).map(move |x| (x, y)));
    places.map(|(x, y)| (turns(y * w + x), x, y)).max_by_key(|one| (one.0, usize::MAX - one.2)).filter(|one| one.0 > 0).map(|(_, x, y)| (x, y))
}

impl Parts {
    pub fn new(all: Vec<Whole>) -> Parts {
        Parts { lately: (0..all.len()).collect(), all: Arc::new(all), known: HashMap::new() }
    }

    pub fn still(&self) -> Parts {
        Parts { all: self.all.clone(), ..Parts::default() }
    }

    fn part(&mut self, which: usize, x: usize, y: usize) -> Part {
        let at = self.lately.iter().position(|one| *one == which).unwrap_or(0);
        self.lately[..=at].rotate_right(1);
        Part { piece: self.all[which].piece, x, y }
    }

    pub fn find(&mut self, (x, y): (i32, i32), size: Size, px: &[u8], sum: u64) -> Option<Part> {
        let first = *self.lately.first()?;
        if x >= 0 && y >= 0 && self.all[first].has((x as usize, y as usize), size, px) {
            return Some(self.part(first, x as usize, y as usize));
        }
        if let Some(known) = self.known.get(&sum) {
            return known.map(|(which, x, y)| self.part(which, x, y));
        }
        let found = busiest(size, px).and_then(|from| self.lately.iter().find_map(|&which| self.all[which].place_of(size, px, from).map(|(x, y)| (which, x, y))));
        let found = found.or_else(|| self.nearest(size, px).map(|which| (which, 0, 0)));
        if self.known.len() > MOST_KNOWN {
            self.known.clear();
        }
        self.known.insert(sum, found);
        found.map(|(which, x, y)| self.part(which, x, y))
    }

    pub fn nearest(&self, size: Size, px: &[u8]) -> Option<usize> {
        let alike = self.all.iter().enumerate().filter(|one| one.1.size == size).filter_map(|(which, one)| {
            let (mut busy, mut equal) = (0, 0);
            for (old, new) in one.dots.windows(2).zip(px.windows(2)).filter(|(old, _)| old[0] != old[1]) {
                (busy, equal) = (busy + 1, equal + (old == new) as usize);
            }
            (equal >= LEAST_BUSY && equal * LEAST_EQUAL.1 >= busy * LEAST_EQUAL.0).then_some((equal, which))
        });
        alike.max_by_key(|one| (one.0, usize::MAX - one.1)).map(|one| one.1)
    }

    pub fn of(&self, piece: usize) -> Option<usize> {
        self.all.iter().position(|one| one.piece == piece)
    }
}
