use game::{read, store};

const NAMES: [&str; 4] = ["CPU_CycleMax", "CPU_CycleLeft", "CPU_Cycles", "PIC_Ticks"];

pub struct Meter {
    at: [usize; 4],
}

fn symbols(core: &[u8]) -> Option<[usize; 4]> {
    let number = |at: usize, size: usize| Some(core.get(at..at + size)?.iter().rev().fold(0usize, |sum, &byte| sum << 8 | byte as usize));
    let (sections, count) = (number(40, 8)?, number(60, 2)?);
    let section = |which: usize| {
        let at = sections + which * 64;
        Some((number(at + 4, 4)?, number(at + 24, 8)?, number(at + 32, 8)?, number(at + 40, 4)?))
    };
    let (_, from, size, texts) = (0..count).filter_map(section).find(|section| section.0 == 2)?;
    let text = section(texts)?.1;
    let find = |name: &str| {
        (from..from + size).step_by(24).find_map(|at| {
            let named = text + number(at, 4)?;
            let end = named + name.len();
            (core.get(named..end)? == name.as_bytes() && core.get(end) == Some(&0)).then(|| number(at + 8, 8))?
        })
    };
    let [a, b, c, d] = NAMES.map(find);
    Some([a?, b?, c?, d?])
}

impl Meter {
    pub fn new() -> Option<Meter> {
        let core = read(&store().join("core/dosbox.wbx")).ok()?;
        Some(Meter { at: symbols(&core)? })
    }

    pub fn now(&self) -> i64 {
        let long = |at: usize| unsafe { std::ptr::read_volatile(at as *const i64) };
        let ticks = unsafe { std::ptr::read_volatile(self.at[3] as *const u32) } as i64;
        let [most, left, open] = [self.at[0], self.at[1], self.at[2]].map(long);
        ticks * most - left - open
    }
}
