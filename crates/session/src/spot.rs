use crate::register::Pointer;
use machine::Regs;
use std::str::FromStr;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Spot {
    pointer: Pointer,
    words: Vec<(bool, Pointer)>,
}

fn word(ram: &[u8], at: usize) -> usize {
    ram.get(at..at + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]) as usize)
}

impl Spot {
    pub fn linear(&self, regs: &Regs, ram: &[u8]) -> usize {
        let start = self.pointer.start(regs);
        let sum = self.words.iter().fold(self.pointer.linear(regs) - start, |sum, (less, at)| {
            let word = word(ram, at.linear(regs));
            if *less { sum.wrapping_sub(word) } else { sum.wrapping_add(word) }
        });
        start + (sum & 0xFFFF)
    }

    pub fn word(&self, regs: &Regs, ram: &[u8]) -> usize {
        word(ram, self.linear(regs, ram))
    }

    pub fn start(&self, regs: &Regs) -> usize {
        self.pointer.start(regs)
    }
}

impl FromStr for Spot {
    type Err = String;

    fn from_str(text: &str) -> Result<Spot, String> {
        let (mut plain, mut words, mut rest) = (String::new(), Vec::new(), text);
        while let Some(open) = rest.find('[') {
            let inside = rest[open + 1..].split_once(']').ok_or(format!("{text}: a [ without its ]"))?;
            let before = rest[..open].trim_end();
            words.push((before.ends_with('-'), inside.0.parse()?));
            plain.push_str(before.trim_end_matches(['+', '-']));
            rest = inside.1.trim_start();
            if plain.ends_with(':') {
                rest = rest.strip_prefix('+').unwrap_or(rest);
            }
        }
        plain.push_str(rest);
        if plain.trim_end().ends_with(':') {
            plain.push('0');
        }
        Ok(Spot { pointer: plain.parse()?, words })
    }
}

#[test]
fn a_spot_counts_with_words_of_the_memory() {
    let mut ram = vec![0u8; 0x200];
    ram[0x120..0x122].copy_from_slice(&[0x34, 0x02]);
    let mut regs = Regs::default();
    "ds".parse::<crate::register::Register>().unwrap().set(&mut regs, 0x10);
    let at = |text: &str| text.parse::<Spot>().unwrap().linear(&regs, &ram);
    assert_eq!(at("ds:[ds:20]+6"), 0x100 + 0x23A);
    assert_eq!(at("ds:6+[ds:20]"), 0x100 + 0x23A);
    assert_eq!(at("ds:300-[ds:20]"), 0x100 + 0xCC);
    assert_eq!(at("ds:[ds:20]"), 0x100 + 0x234);
    assert_eq!(at("ds:20"), 0x120);
    assert!("ds:[ds:20".parse::<Spot>().is_err());
}
