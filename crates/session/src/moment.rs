use crate::kept::{Put, Take};

const MAGIC: &[u8] = b"port moment 1";

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Origin {
    pub game: String,
    pub core: String,
    pub disk: String,
    pub settings: String,
    pub joysticks: [bool; 2],
    pub changed: Vec<(String, Vec<u8>)>,
    pub sectors: Vec<(u64, Vec<u8>)>,
}

#[derive(Clone)]
pub struct Moment {
    pub origin: Origin,
    pub session: Vec<u8>,
    pub machine: Vec<u8>,
}

impl Moment {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut to = Put::default();
        to.bytes(MAGIC);
        let Origin { game, core, disk, settings, joysticks, changed, sectors } = &self.origin;
        [game, core, disk, settings].into_iter().for_each(|text| to.text(text));
        joysticks.iter().for_each(|&one| to.number(one));
        to.number(changed.len() as u64);
        for (name, data) in changed {
            to.text(name);
            to.bytes(data);
        }
        to.number(sectors.len() as u64);
        for (at, data) in sectors {
            to.number(*at);
            to.bytes(data);
        }
        to.bytes(&self.session);
        to.bytes(&self.machine);
        to.into_bytes()
    }

    pub fn from_bytes(data: &[u8]) -> Result<Moment, String> {
        let mut from = Take::new(data);
        if from.bytes() != Ok(MAGIC) {
            return Err("this is not a saved moment".to_string());
        }
        let origin = Origin {
            game: from.text()?,
            core: from.text()?,
            disk: from.text()?,
            settings: from.text()?,
            joysticks: [from.flag()?, from.flag()?],
            changed: (0..from.number()?).map(|_| Ok((from.text()?, from.bytes()?.to_vec()))).collect::<Result<_, String>>()?,
            sectors: (0..from.number()?).map(|_| Ok((from.number()?, from.bytes()?.to_vec()))).collect::<Result<_, String>>()?,
        };
        Ok(Moment { origin, session: from.bytes()?.to_vec(), machine: from.bytes()?.to_vec() })
    }
}

impl Origin {
    pub fn differs(&self, other: &Origin) -> Option<&'static str> {
        [
            (self.core != other.core, "with another core"),
            (self.disk != other.disk, "with another disk"),
            (self.settings != other.settings, "with other settings"),
            (self.joysticks != other.joysticks, "with other joysticks"),
        ]
        .into_iter()
        .find_map(|(differs, how)| differs.then_some(how))
    }
}
