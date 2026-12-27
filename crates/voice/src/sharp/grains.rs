use super::letters::FULL;
use super::looks::{Lean, Node, What, ART};
use super::{parts_of, Paper, Sharp};
use crate::words::Ground;

const CORNERS: [(i32, i32); 4] = [(-1, -1), (1, -1), (-1, 1), (1, 1)];

#[derive(Clone, Copy)]
struct Spot {
    under: u32,
    base: u8,
    grain: Option<u8>,
}

impl Sharp {
    pub fn grain(&mut self, paper: &Paper, at: usize, color: u8, ground: &mut dyn Ground) -> bool {
        let Some(own) = self.arts.has_grains().then(|| self.spot(paper, at, ground)).flatten() else { return false };
        let own = Spot { grain: Some(color), ..own };
        for place in paper.around(at, 1).collect::<Vec<usize>>() {
            let Some(spot) = (if place == at { Some(own) } else { self.spot(paper, place, ground) }) else { continue };
            let grains = CORNERS.map(|(dx, dy)| {
                [(dx, 0), (0, dy), (dx, dy)].map(|(dx, dy)| {
                    let beside = paper.beside(place, dx, dy)?;
                    if beside == at { Some(color) } else { self.spot(paper, beside, ground)?.grain }
                })
            });
            let look = self.shaped(spot, &grains);
            let value = if place == at { color } else { paper.get(ground, place) };
            if place == at || self.there(paper.first + place, value) != look {
                self.put(paper.first + place, value, look);
            }
        }
        true
    }

    fn spot(&self, paper: &Paper, at: usize, ground: &mut dyn Ground) -> Option<Spot> {
        let value = paper.get(ground, at);
        self.spot_of(self.there(paper.first + at, value), value)
    }

    fn spot_of(&self, look: u32, value: u8) -> Option<Spot> {
        let holds = |art: u32| art & ART != 0 && self.arts.is_grained(parts_of(art));
        match self.nodes.get(look) {
            Some(&Node { what: What::Ink(_), value: ink, under, base, lean }) => {
                let below = self.spot_of(under, base)?;
                Some(if lean.is_none() { Spot { grain: Some(ink), ..below } } else { below })
            }
            Some(&Node { what: What::Art(art), .. }) => holds(art).then_some(Spot { under: look, base: value, grain: None }),
            None => holds(look).then_some(Spot { under: look, base: value, grain: None }),
        }
    }

    fn shaped(&mut self, spot: Spot, grains: &[[Option<u8>; 3]; 4]) -> u32 {
        let zoom = self.zoom;
        let mut under = (spot.under, spot.base);
        let Some(color) = spot.grain else {
            for (&(dx, dy), &[side, over, _]) in CORNERS.iter().zip(grains) {
                if let (Some(color), Some(_)) = (side, over) {
                    let cover = self.letters.covers.id(&corner(zoom, (dx, dy)));
                    let lean = Lean { dx: dx as i8, dy: 0, value: color };
                    under = (self.above(What::Ink(cover), color, under, Some(lean)), under.1);
                }
            }
            return under.0;
        };
        let mut cover = self.letters.covers.get(FULL).to_vec();
        for (&way, _) in CORNERS.iter().zip(grains).filter(|(_, near)| near.iter().all(Option::is_none)) {
            cover.iter_mut().zip(corner(zoom, way)).for_each(|(much, cut)| *much -= cut);
        }
        let cover = self.letters.covers.id(&cover);
        self.above(What::Ink(cover), color, under, None)
    }
}

fn corner(zoom: usize, (dx, dy): (i32, i32)) -> Vec<u8> {
    let far = |at: usize, way: i32| if way < 0 { at } else { zoom - 1 - at } as f32;
    let much = |n: usize| (zoom as f32 / 2.0 - far(n % zoom, dx) - far(n / zoom, dy) - 0.5).clamp(0.0, 1.0);
    (0..zoom * zoom).map(|n| (much(n) * 255.0) as u8).collect()
}
