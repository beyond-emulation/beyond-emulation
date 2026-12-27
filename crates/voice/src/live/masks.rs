use super::{into_mind, Live, Mind, Need, Place, Regs, Word, World, STEPS};
use crate::stage::{Chips, Stage, View, COLOURS};
use std::collections::BTreeMap;

type Observer = Box<dyn FnMut(&World, &Regs)>;
pub type Observers = BTreeMap<Place, Observer>;

pub(super) fn observers(live: &Live) -> Observers {
    let mut observers = Observers::new();
    let Some(clear) = live.clear() else { return observers };
    for statement in live.statements.iter().filter(|s| s.program.known.contains_key("mask")) {
        let clear = clear.clone();
        let program = statement.program.clone();
        let place = statement.place.clone();
        let mut scratch = None;
        let observe = move |world: &World, regs: &Regs| {
            if !clear.observing() { return; }
            let mut mind = Mind::new(program.clone());
            into_mind(regs, &mut mind);
            mind.base = world.segment(&place.part).unwrap_or(0);
            let stage = scratch.get_or_insert_with(Stage::new);
            stage.take(&[0; COLOURS], &Chips::default());
            let mut view = View { stage, memory: world.ram, picture: world.picture_memory() };
            if mind.run(&mut view, STEPS) != Need::Done || view.stage.words.len() != 1 { return; }
            if let Some(mask @ Word::Mask { .. }) = view.stage.words.pop() {
                view.stage.memory.clear();
                view.stage.picture.clear();
                clear.said(&mask, &mut view);
            }
        };
        observers.insert(statement.place.clone(), Box::new(observe));
    }
    observers
}
