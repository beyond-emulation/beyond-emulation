use crate::links::{is_served, Needs};
use game::{Game, Offered};
use session::{Canvas, Change, Put, Session, Take, World};
use std::cell::Cell;

const NAME: &str = "Sharp panel lettering";

struct Panels {
    of: String,
    all: Vec<(Box<dyn Change>, Cell<bool>)>,
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    let Some(data) = game.data("voice/sharp.toml")? else { return Ok(Vec::new()) };
    let sheet = data.get("letters").and_then(|l| l.get("sheet")).and_then(|v| v.as_str());
    let (Some(of), Some(sheet)) = (data.get("name").and_then(|v| v.as_str()), sheet) else {
        return Ok(Vec::new());
    };
    let panels = layer::cheats::panels(game, sheet)?;
    if panels.is_empty() {
        return Ok(Vec::new());
    }
    let all = panels.into_iter().map(|(panel, _)| (panel, Cell::new(false))).collect();
    Ok(vec![(Box::new(Panels { of: of.to_string(), all }), true)])
}

pub fn sync(s: &Session, list: &mut Vec<(String, bool)>, needs: &Needs) {
    let Some(panels) = s.change::<Panels>(NAME) else { return };
    list.retain(|(name, _)| name != NAME);
    let on = |id: &str| list.iter().any(|(name, enabled)| *enabled && name == id);
    let sharp = is_served(list, needs, &panels.of);
    for (panel, visible) in &panels.all {
        visible.set(sharp && on(panel.name()));
    }
}

impl Change for Panels {
    fn name(&self) -> &str {
        NAME
    }

    fn keep(&self, _: &mut Put) {}

    fn restore(&mut self, _: &mut Take) -> Result<(), String> {
        Ok(())
    }

    fn paint(&self, world: &World, canvas: &mut Canvas) {
        let mut right = 0;
        for (panel, visible) in &self.all {
            if visible.get() {
                let width = panel.room().right;
                if right + width > canvas.layout.right {
                    return;
                }
                canvas.layout.taken.right = right;
                panel.paint(world, canvas);
                right += width;
            }
        }
    }
}
