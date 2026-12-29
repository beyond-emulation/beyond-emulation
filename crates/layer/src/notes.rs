use crate::config::{Action, Note, Spec};
use crate::controls::Shared;
use session::{Canvas, Change, Place, Put, Regs, Take, World};
use std::rc::Rc;

struct Shown {
    which: usize,
    until: u64,
    text: String,
}

pub struct Notes {
    spec: Spec,
    shared: Rc<Shared>,
    stops: Vec<(usize, bool)>,
    shown: Option<Shown>,
}

impl Notes {
    pub fn new(spec: Spec, shared: Rc<Shared>) -> Self {
        shared.flags[&spec.name].on.set(spec.on);
        let mut all = Self { spec, shared, stops: Vec::new(), shown: None };
        let stops = |(which, note): (usize, &Note)| note.at.iter().map(move |_| (which, false)).chain(note.end.iter().map(move |_| (which, true))).collect::<Vec<_>>();
        all.stops = all.notes().iter().enumerate().flat_map(stops).collect();
        all
    }

    fn notes(&self) -> &[Note] {
        let Action::Notes { notes } = &self.spec.action else { unreachable!() };
        notes
    }

    fn matches(&self, w: &World) -> bool {
        let fields = &self.shared.fields;
        fields.matches(w, &self.spec.when) && (self.spec.unless.is_empty() || !fields.matches(w, &self.spec.unless))
    }

    fn said(&self, w: &World) -> Option<String> {
        if self.shared.page_open(self.name()) || !self.matches(w) {
            return None;
        }
        let fields = &self.shared.fields;
        let passed = self.shown.as_ref().filter(|shown| w.clock < shown.until && fields.matches(w, &self.notes()[shown.which].keep));
        passed.map(|shown| shown.text.clone()).or_else(|| {
            let stands = self.notes().iter().find(|note| note.at.is_none() && fields.matches(w, &note.when));
            stands.map(|note| fields.expand(w, &note.say))
        })
    }
}

impl Change for Notes {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn places(&self) -> Vec<Place> {
        self.spec.places()
    }

    fn keep(&self, to: &mut Put) {
        to.number(self.shared.flags[self.name()].on.get());
        to.option(self.shown.as_ref().map(|shown| shown.which as u64));
        if let Some(shown) = &self.shown {
            to.number(shown.until);
            to.text(&shown.text);
        }
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.shared.flags[self.name()].on.set(from.flag()?);
        self.shown = None;
        if let Some(which) = from.option()? {
            let shown = Shown { which: which as usize, until: from.number()?, text: from.text()? };
            self.shown = Some(shown).filter(|shown| shown.which < self.notes().len());
        }
        Ok(())
    }

    fn switched(&mut self, _: &mut World, on: bool) {
        self.shared.flags[self.name()].on.set(on);
        self.shown = None;
        self.shared.say(self.name(), None);
    }

    fn at(&mut self, which: usize, w: &mut World, _: &mut Regs) {
        let (which, is_end) = self.stops[which];
        let note = &self.notes()[which];
        let until = w.clock + note.ms;
        if is_end {
            self.shown.iter_mut().filter(|shown| shown.which == which && shown.until == u64::MAX).for_each(|shown| shown.until = until);
        } else if self.matches(w) && self.shared.fields.matches(w, &note.when) {
            let until = if note.end.is_some() { u64::MAX } else { until };
            self.shown = Some(Shown { which, until, text: self.shared.fields.expand(w, &note.say) });
        }
    }

    fn tick(&mut self, w: &mut World) {
        if self.shown.as_ref().is_some_and(|shown| w.clock >= shown.until) {
            self.shown = None;
        }
        self.shared.say(self.name(), self.said(w).map(|text| (2, text)));
    }

    fn paint(&self, w: &World, canvas: &mut Canvas) {
        let Some(place) = self.shared.note(canvas, self.said(w).map(|text| (2, text))) else { return };
        self.shared.charts.iter().for_each(|chart| chart.lift_arrow(canvas, place));
    }

    fn told(&self) -> String {
        self.shown.as_ref().map(|shown| shown.text.clone()).unwrap_or_default()
    }
}
