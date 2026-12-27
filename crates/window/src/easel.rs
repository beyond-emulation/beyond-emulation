use session::{Layout, Picture, Session};
use std::ops::Range;
use std::time::{Duration, Instant};

const WHOLE: Duration = Duration::from_millis(100);
const REACH: usize = 8;

type Size = (usize, usize);

#[derive(Clone, Copy, PartialEq)]
pub struct Plan {
    pub layout: Layout,
    pub scale: Size,
    pub size: Size,
}

#[derive(Default)]
pub struct Easel {
    plan: Option<Plan>,
    whole: Option<Instant>,
    dots: Picture,
    small: Picture,
    spare: Picture,
}

fn unlike(old: &Picture, new: &Picture) -> Range<usize> {
    if (old.width, old.height) != (new.width, new.height) {
        return 0..new.height;
    }
    let mut rows = old.pixels.chunks_exact(new.width.max(1)).zip(new.pixels.chunks_exact(new.width.max(1)));
    let Some(first) = rows.position(|(old, new)| old != new) else { return 0..0 };
    let last = rows.rposition(|(old, new)| old != new).map_or(first, |after| first + 1 + after);
    first..last + 1
}

impl Easel {
    pub fn forget(&mut self) {
        self.plan = None;
    }

    pub fn rows(&mut self, s: &mut Session, plan: Plan) -> Range<usize> {
        let high = plan.layout.dots().1;
        let dots = s.dots();
        let own = unlike(&self.dots, &dots);
        self.dots = dots;
        if self.plan != Some(plan) || self.whole.is_none_or(|at| at.elapsed() >= WHOLE) {
            (self.plan, self.whole) = (Some(plan), Some(Instant::now()));
            s.picture((1, 1), &mut self.small);
            return 0..high;
        }
        let top = plan.layout.top;
        let mut rows = own.start + top..own.end + top;
        if own.is_empty() {
            s.picture((1, 1), &mut self.spare);
            rows = unlike(&self.small, &self.spare);
            std::mem::swap(&mut self.small, &mut self.spare);
        }
        if rows.is_empty() { rows } else { rows.start.saturating_sub(REACH)..(rows.end + REACH).min(high) }
    }
}
