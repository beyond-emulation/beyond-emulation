use crate::config::Spec;
use crate::controls::Shared;
use session::{Canvas, Change, Put, Take, World};
use std::rc::Rc;

pub struct Reticle {
    spec: Spec,
    shared: Rc<Shared>,
    center: [usize; 2],
}

impl Reticle {
    pub fn new(spec: Spec, shared: Rc<Shared>, center: [usize; 2]) -> Self {
        Self { spec, shared, center }
    }
}

impl Change for Reticle {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn keep(&self, _: &mut Put) {}

    fn restore(&mut self, _: &mut Take) -> Result<(), String> {
        Ok(())
    }

    fn paint(&self, world: &World, canvas: &mut Canvas) {
        let fields = &self.shared.fields;
        let [x, y] = self.center;
        let layout = canvas.layout;
        if x >= layout.game.0 || y >= layout.game.1 || self.shared.page_open(self.name())
            || !fields.matches(world, &self.spec.when)
            || !self.spec.unless.is_empty() && fields.matches(world, &self.spec.unless)
        {
            return;
        }
        let (sx, sy) = layout.scale;
        let (cx, cy) = ((layout.left + x) * sx, (layout.top + y) * sy);
        let offset = |p: usize, origin: usize, scale: usize| {
            (p as f64 + 0.5 - origin as f64) / scale as f64 - 0.5
        };
        for v in cy.saturating_sub(sy)..(cy + 2 * sy).min(canvas.height) {
            let dy = offset(v, cy, sy);
            for u in cx.saturating_sub(sx)..(cx + 2 * sx).min(canvas.width) {
                let dx = offset(u, cx, sx);
                let square = dx * dx + dy * dy;
                if square <= 1.375 * 1.375 {
                    canvas.pixels[v * canvas.width + u] = if square <= 0.7 * 0.7 { 0xffffffff } else { 0xff000000 };
                }
            }
        }
    }
}
