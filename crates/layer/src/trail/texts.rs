use crate::fields::Fields;
use session::World;

const BLOCK: usize = 512;
const NODE: usize = 10;
const DEEPEST: usize = 64;
const TURN: usize = 67;
const ROUND: usize = 51;
const EACH: usize = 23;
const NO_TEXT: &str = "**ERR**";
const MESSAGES: u16 = 15_000;
const LINES: u16 = 50;
const ITEMS: u16 = 14_000;
const SIGNS: [(char, &str); 3] = [('w', " of "), ('x', " potion "), ('y', " scroll ")];
const SMALL: [&str; 11] = ["of", "the", "a", "an", "and", "or", "to", "on", "for", "by", "gp/week"];

pub struct Texts(pub Vec<u8>);

fn number(w: &World, at: usize) -> Option<usize> {
    (at + 2 <= w.ram.len()).then(|| usize::from(w.word(at)))
}

fn spelled(text: &str) -> String {
    let whole = SIGNS.iter().fold(text.to_string(), |text, (sign, word)| text.replace(*sign, word));
    whole.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn titled(text: &str) -> String {
    let word = |(place, word): (usize, &str)| {
        let small = word.to_lowercase();
        if place > 0 && SMALL.contains(&small.as_str()) {
            return small;
        }
        let mut letters = small.chars();
        letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
    };
    spelled(text).split(' ').enumerate().map(word).collect::<Vec<_>>().join(" ")
}

impl Texts {
    fn slot(&self, fields: &Fields, w: &World, near: usize, wanted: u16) -> Option<usize> {
        let pointer = |name: &str| fields.get(w, name).map(|to| near + to as usize);
        let (tree, index, wanted) = (pointer("text_tree")?, pointer("text_index")?, usize::from(wanted));
        let mut which = fields.get(w, "text_root")? as usize;
        for _ in 0..DEEPEST {
            let part = |part: usize| number(w, tree + which * NODE + part * 2);
            let (first, last) = (part(0)?, part(1)?);
            which = match () {
                _ if which == 0 => return None,
                _ if wanted < first => part(3)?,
                _ if wanted > last => part(4)?,
                _ => return number(w, index + (part(2)? + wanted - first) * 2),
            };
        }
        None
    }

    pub fn read(&self, fields: &Fields, w: &World, near: usize, wanted: u16) -> Option<String> {
        let slot = self.slot(fields, w, near, wanted)?;
        let at = (slot / 256 + fields.get(w, "text_first")? as usize) * BLOCK + slot % 256 * 2;
        let size = usize::from(*self.0.get(at)?);
        let letters = self.0.get(at + 1..at + 1 + size)?;
        let turn = TURN * (usize::from(wanted) % ROUND);
        let plain = |(place, &letter): (usize, &u8)| (usize::from(letter) + (1 << 14) - turn - EACH * (place + 1)) as u8 as char;
        Some(letters.iter().enumerate().map(plain).collect::<String>()).filter(|text| text != NO_TEXT)
    }

    pub fn item(&self, fields: &Fields, w: &World, near: usize, item: u16, is_known: bool) -> Option<String> {
        self.read(fields, w, near, ITEMS + 2 * item + u16::from(is_known)).map(|text| titled(&text))
    }

    pub fn message(&self, fields: &Fields, w: &World, near: usize, message: i16) -> Vec<String> {
        let Some(first) = u16::try_from(message).ok().and_then(|message| LINES.checked_mul(message)?.checked_add(MESSAGES)) else { return Vec::new() };
        let lines = (first..).map_while(|line| self.read(fields, w, near, line));
        lines.map(|line| spelled(line.trim_start_matches(['@', '$', '^']))).filter(|line| !line.is_empty()).collect()
    }
}
