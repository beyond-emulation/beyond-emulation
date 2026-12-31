use std::cmp::Reverse;
use std::collections::BinaryHeap;

const FREE: f64 = 1.5;
const SIDES: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
const COST_BY_POINTS_TO_SHORE: [f64; 3] = [1., 3., 1.5];
const COST_BEYOND_EDGE: f64 = 1.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lead {
    Straight,
    Turn { at: [f64; 2], far: f64 },
    DeadEnd { at: [f64; 2], far: f64 },
}

pub struct Field {
    pub wide: usize,
    pub open: Vec<bool>,
}

fn apart(from: [f64; 2], to: [f64; 2]) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

impl Field {
    fn is_open(&self, x: i32, y: i32) -> bool {
        let wide = self.wide as i32;
        (0..wide).contains(&x) && (0..wide).contains(&y) && self.open[(y * wide + x) as usize]
    }

    fn holds(&self, at: [f64; 2]) -> bool {
        at.iter().all(|n| *n >= 0. && *n <= (self.wide - 1) as f64)
    }

    fn at(&self, n: usize) -> [f64; 2] {
        [(n % self.wide) as f64, (n / self.wide) as f64]
    }

    fn is_edge(&self, n: usize) -> bool {
        self.at(n).iter().any(|k| *k == 0. || *k == (self.wide - 1) as f64)
    }

    fn is_clear(&self, from: [f64; 2], to: [f64; 2]) -> bool {
        let steps = (apart(from, to) * 2.).ceil().max(1.);
        let line = (0..=steps as usize).map(|n| [0, 1].map(|k| from[k] + (to[k] - from[k]) * n as f64 / steps));
        let counts = |at: &[f64; 2]| apart(*at, from) > FREE && apart(*at, to) > FREE && self.holds(*at);
        line.filter(counts).all(|at| {
            let [x, y] = at.map(|n| n.floor() as i32);
            let [x_next, y_next] = at.map(|n| n.ceil() as i32);
            self.is_open(x, y) && self.is_open(x_next, y) && self.is_open(x, y_next) && self.is_open(x_next, y_next)
        })
    }

    fn nearest_open(&self, to: [f64; 2]) -> Option<usize> {
        let [x, y] = to.map(|n| n.round() as i32);
        let around = (-3..=3).flat_map(|dy| (-3..=3).map(move |dx| (x + dx, y + dy))).filter(|(x, y)| self.is_open(*x, *y));
        around.map(|(x, y)| y as usize * self.wide + x as usize).min_by(|one, other| apart(self.at(*one), to).total_cmp(&apart(self.at(*other), to)))
    }

    fn points_to_shore(&self) -> Vec<usize> {
        let mut points = vec![0; self.open.len()];
        let wide = self.wide as i32;
        for n in (0..self.open.len()).filter(|n| !self.open[*n]) {
            let (x, y) = (n as i32 % wide, n as i32 / wide);
            for (dx, dy) in (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))) {
                if (0..wide).contains(&(x + dx)) && (0..wide).contains(&(y + dy)) {
                    let beside = &mut points[((y + dy) * wide + x + dx) as usize];
                    let far = i32::max(dx.abs(), dy.abs()).max(1) as usize;
                    *beside = if *beside == 0 { far } else { far.min(*beside) };
                }
            }
        }
        points
    }

    fn spread(&self, start: usize) -> (Vec<f64>, Vec<usize>) {
        let (wide, shore) = (self.wide as i32, self.points_to_shore());
        let mut cost = vec![f64::INFINITY; self.open.len()];
        let mut came = vec![start; self.open.len()];
        let mut next = BinaryHeap::from([(Reverse(0u64), start)]);
        cost[start] = 0.;
        while let Some((Reverse(thousandths), n)) = next.pop() {
            if thousandths as f64 / 1000. > cost[n] + 0.01 {
                continue;
            }
            let (x, y) = (n as i32 % wide, n as i32 / wide);
            let sides = SIDES.into_iter().filter(|(dx, dy)| self.is_open(x + dx, y + dy) && self.is_open(x + dx, y) && self.is_open(x, y + dy));
            for (dx, dy) in sides {
                let to = ((y + dy) * wide + x + dx) as usize;
                let by = cost[n] + f64::from(dx * dx + dy * dy).sqrt() * COST_BY_POINTS_TO_SHORE[shore[to]];
                if by + 0.01 < cost[to] {
                    (cost[to], came[to]) = (by, n);
                    next.push((Reverse((by * 1000.) as u64), to));
                }
            }
        }
        (cost, came)
    }

    pub fn lead(&self, from: [f64; 2], to: [f64; 2]) -> Lead {
        if self.is_clear(from, to) {
            return Lead::Straight;
        }
        let Some(start) = self.nearest_open(from) else { return Lead::Straight };
        let (cost, came) = self.spread(start);
        let to_goal = |n: &usize| apart(self.at(*n), to);
        let in_all = |n: &usize| cost[*n] + to_goal(n) * COST_BEYOND_EDGE;
        let reached = (0..cost.len()).filter(|n| cost[*n].is_finite());
        let out = reached.clone().filter(|n| !self.holds(to) && self.is_edge(*n)).min_by(|one, other| in_all(one).total_cmp(&in_all(other)));
        let end = out.or_else(|| reached.min_by(|one, other| to_goal(one).total_cmp(&to_goal(other)))).unwrap_or(start);
        let gets_there = out.is_some() || to_goal(&end) <= FREE;
        let back = std::iter::successors(Some(end), |n| (*n != start).then(|| came[*n]));
        let way: Vec<_> = back.map(|n| self.at(n)).collect();
        let far = way.windows(2).map(|leg| apart(leg[0], leg[1])).sum::<f64>() + if gets_there { to_goal(&end) } else { 0. };
        let at = way.iter().find(|at| self.is_clear(from, **at)).copied().unwrap_or(way[way.len().saturating_sub(3)]);
        if gets_there { Lead::Turn { at, far } } else { Lead::DeadEnd { at, far } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(rows: &[&str]) -> Field {
        Field { wide: rows.len(), open: rows.iter().flat_map(|row| row.chars().map(|c| c != '~')).collect() }
    }

    #[test]
    fn round_a_lake() {
        let lake = field(&["............", "............", "............", "....~~~~....", "....~~~~....", "....~~~~....", "....~~~~....", "....~~~~....", "............", "............", "............", "............"]);
        assert_eq!(lake.lead([1., 1.], [10., 1.]), Lead::Straight);
        let Lead::Turn { at: [x, y], far } = lake.lead([1., 5.], [10., 5.]) else { panic!("no turn") };
        assert!((y <= 2. || y >= 8.) && x > 1. && far > 9. && far < 20., "{x} {y} {far}");
        assert!(matches!(lake.lead([1., 5.], [30., 5.]), Lead::Turn { .. }));
    }

    #[test]
    fn out_of_a_square_of_houses() {
        let village = field(&["...........", "...........", "...~...~...", "...........", "...........", "...........", "...~...~...", "...........", "...........", "...........", "..........."]);
        let Lead::Turn { at: [x, y], .. } = village.lead([5., 4.], [1., 0.]) else { panic!("no turn") };
        assert!((x - 3.).hypot(y - 2.) > 1., "{x} {y}");
        assert_eq!(village.lead([5., 4.], [5., 10.]), Lead::Straight);
    }

    #[test]
    fn no_way_over_a_strait() {
        let strait = field(&["....~~....", "....~~....", "....~~....", "....~~....", "....~~....", "....~~....", "....~~....", "....~~....", "....~~....", "....~~...."]);
        let Lead::DeadEnd { at: [x, _], far } = strait.lead([1., 1.], [8., 8.]) else { panic!("a way") };
        assert!(x <= 3. && far < 9., "{x} {far}");
        assert!(matches!(strait.lead([1., 1.], [1., 30.]), Lead::Straight));
    }
}
