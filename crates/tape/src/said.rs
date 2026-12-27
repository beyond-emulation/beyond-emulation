use crate::tape::Tape;
use session::{area_of, kind_of, Area, Event, Kind, Raw};
use std::ops::Range;

const WINDOW: usize = 40;
const LETTERS: Range<u8> = 0x21..0x7F;
const MOST_READS: usize = 6;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Number {
    pub value: u32,
    pub reads: Vec<Event>,
    pub just_before: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Said {
    pub first: Event,
    pub last: Event,
    pub numbers: Vec<Number>,
}

struct Sought {
    letters: Vec<u8>,
    numbers: Vec<Range<usize>>,
    back: Vec<usize>,
}

fn letters_of(value: u32, bytes: u32) -> impl Iterator<Item = u8> {
    value.to_le_bytes().into_iter().take(bytes as usize).filter(|letter| LETTERS.contains(letter)).map(|letter| letter.to_ascii_uppercase())
}

impl Sought {
    fn new(text: &str) -> Sought {
        let (mut letters, mut numbers, mut last) = (Vec::new(), Vec::<Range<usize>>::new(), b' ');
        for letter in text.bytes() {
            if LETTERS.contains(&letter) {
                let at = letters.len();
                match numbers.last_mut().filter(|_| letter.is_ascii_digit() && last.is_ascii_digit()) {
                    Some(number) => number.end = at + 1,
                    None if letter.is_ascii_digit() => numbers.push(at..at + 1),
                    None => {}
                }
                letters.push(letter.to_ascii_uppercase());
            }
            last = letter;
        }
        let mut back = vec![0; letters.len()];
        for at in 1..letters.len() {
            let mut same = back[at - 1];
            while same > 0 && letters[same] != letters[at] {
                same = back[same - 1];
            }
            back[at] = same + (letters[same] == letters[at]) as usize;
        }
        Sought { letters, numbers, back }
    }

    fn next(&self, mut same: usize, letter: u8) -> usize {
        if same == self.letters.len() {
            same = self.back[same - 1];
        }
        while same > 0 && self.letters[same] != letter {
            same = self.back[same - 1];
        }
        same + (self.letters[same] == letter) as usize
    }

    fn value(&self, number: &Range<usize>) -> Option<u32> {
        std::str::from_utf8(&self.letters[number.clone()]).ok()?.parse().ok()
    }
}

fn is_a_read(raw: &Raw) -> bool {
    kind_of(raw) == Kind::Read && area_of(raw) == Area::Memory
}

impl Tape {
    fn where_said(&self, sought: &Sought) -> Vec<(u32, u64)> {
        let mut same = vec![0; self.doers().len()];
        let mut found = Vec::new();
        for some in (0..self.entries.len()).collect::<Vec<_>>().chunks(WINDOW) {
            for (from, block) in self.many(some, |entry, block| (entry.from.number, block)) {
                for (which, raw) in block.events.iter().enumerate().filter(|(_, raw)| is_a_read(raw)) {
                    for letter in letters_of(raw.value, raw.meta >> 6 & 7) {
                        let same = &mut same[raw.by as usize];
                        *same = sought.next(*same, letter);
                        if *same == sought.letters.len() {
                            found.push((raw.by, from + which as u64));
                        }
                    }
                }
            }
        }
        found
    }

    fn letters_back(&self, sought: &Sought, by: u32, last: u64) -> Vec<Event> {
        let mut read = Vec::with_capacity(sought.letters.len());
        let events = self.events().kinds(Kind::Read).numbers(0..last + 1).back();
        for event in events.filter(|event| event.by == by && event.area == Area::Memory) {
            for letter in letters_of(event.value, event.bytes).collect::<Vec<_>>().into_iter().rev() {
                let is_it = sought.letters.len().checked_sub(read.len() + 1).is_some_and(|at| sought.letters[at] == letter);
                if is_it {
                    read.push(event);
                }
            }
            if read.len() == sought.letters.len() {
                break;
            }
        }
        read.reverse();
        read
    }

    pub fn said(&self, text: &str) -> Vec<Said> {
        let sought = Sought::new(text);
        if sought.letters.is_empty() {
            return Vec::new();
        }
        let mut all = Vec::new();
        for (by, last) in self.where_said(&sought) {
            let read = self.letters_back(&sought, by, last);
            let (Some(&first), Some(&last)) = (read.first(), read.last()) else { continue };
            let from = self.steps().iter().rev().find(|mark| mark.number <= first.number).map_or(0, |mark| mark.number);
            let numbers = sought.numbers.iter().filter_map(|number| {
                let value = sought.value(number)?;
                let to = read.get(number.start)?.number;
                let is_it = |event: &Event| event.value == value && event.area == Area::Memory && event.by != by;
                let reads = |from: u64| self.events().kinds(Kind::Read).numbers(from..to).back().filter(is_it).take(MOST_READS).collect::<Vec<Event>>();
                let after_letter = number.start.checked_sub(1).map_or(from, |at| read[at].number);
                let near = reads(after_letter);
                let just_before = !near.is_empty();
                Some(Number { value, reads: if just_before { near } else { reads(from) }, just_before })
            });
            all.push(Said { first, last, numbers: numbers.collect() });
        }
        all
    }
}
