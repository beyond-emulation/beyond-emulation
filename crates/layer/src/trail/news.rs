use super::party::{class, Record, ASHES, DEAD, STONED};
use chart::What;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Known {
    pub status: u16,
    pub level: u16,
    pub class: u16,
}

impl Known {
    pub fn of(record: Record) -> Known {
        Known { status: record.status(), level: record.level(), class: record.class() }
    }

    pub fn news(self, was: Known, name: &str) -> Vec<(What, String)> {
        let mut news = Vec::new();
        if self.class != was.class {
            return vec![(What::Other, format!("{name} is now a {}.", class(self.class)))];
        }
        if self.level > was.level {
            news.push((What::Level, format!("{name} reached level {}.", self.level)));
        }
        if self.level < was.level {
            news.push((What::Level, format!("{name} was drained to level {}.", self.level)));
        }
        if self.status != was.status {
            news.extend(self.fate(was, name));
        }
        news
    }

    fn fate(self, was: Known, name: &str) -> Option<(What, String)> {
        let told = |what, said: &str| Some((what, format!("{name} {said}.")));
        match self.status {
            STONED => told(What::Death, "was turned to stone"),
            DEAD => told(What::Death, "died"),
            ASHES => told(What::Death, "was turned to ashes"),
            lost if lost > ASHES => told(What::Death, "is lost for ever"),
            _ if was.status == DEAD || was.status == ASHES => told(What::Cure, "was raised from the dead"),
            _ if was.status == STONED => told(What::Cure, "was turned back from stone"),
            _ => None,
        }
    }
}
