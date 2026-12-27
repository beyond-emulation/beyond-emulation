use session::{Ask, Change, Put, Take, World};
use std::cell::Cell;
use std::rc::Rc;

const RATES: [(&str, u32); 2] = [("Speed 2x", 2), ("Speed 4x", 4)];

#[derive(Default)]
pub struct Pace {
    on: [Cell<bool>; RATES.len()],
}

pub struct Faster {
    pace: Rc<Pace>,
    which: usize,
    stale: bool,
}

impl Pace {
    pub fn rate(&self) -> u32 {
        self.on.iter().zip(RATES).filter(|one| one.0.get()).map(|one| one.1.1).max().unwrap_or(1)
    }

    pub fn switches(self: &Rc<Pace>) -> Vec<Faster> {
        (0..RATES.len()).map(|which| Faster { pace: self.clone(), which, stale: false }).collect()
    }
}

impl Faster {
    fn ask(&mut self, world: &mut World) {
        self.stale = false;
        world.asks.push(Ask::Speed(self.pace.rate() as f32));
    }
}

impl Change for Faster {
    fn name(&self) -> &str {
        RATES[self.which].0
    }

    fn switched(&mut self, world: &mut World, on: bool) {
        self.pace.on[self.which].set(on);
        self.ask(world);
    }

    fn tick(&mut self, world: &mut World) {
        if self.stale {
            self.ask(world);
        }
    }

    fn told(&self) -> String {
        format!("the game runs at {}x", self.pace.rate())
    }

    fn keep(&self, to: &mut Put) {
        to.number(self.pace.on[self.which].get());
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.pace.on[self.which].set(from.flag()?);
        self.stale = true;
        Ok(())
    }
}
