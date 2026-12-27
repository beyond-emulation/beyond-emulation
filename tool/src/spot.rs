use session::{Place, Pointer, Regs, Session};

const A_LINE: usize = 16;

pub fn spot(session: &Session, text: &str) -> Result<usize, String> {
    if let Some(address) = text.strip_prefix('@') {
        return usize::from_str_radix(address, 16).map_err(|_| format!("{text} is no address: write @ and a hex number"));
    }
    if text.matches(':').count() == 1 && !text.split(':').next().unwrap_or_default().contains('+') {
        return Ok(text.parse::<Pointer>()?.linear(&session.registers()));
    }
    let place: Place = text.parse()?;
    session.parts().linear(&place).map(|at| at as usize).ok_or_else(|| {
        let known = session.parts().known().iter().any(|part| part.name == place.part) || session.parts().pieces().is_some_and(|pieces| pieces.holds(&place));
        format!("{} is {}", place.part, if known { "not in memory now" } else { "no program file of this game" })
    })
}

pub fn named(session: &Session, at: usize) -> String {
    session.parts().place_of(at as u32).map_or_else(|| format!("@{at:05X}"), |place| place.to_string())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

pub fn show(session: &Session, at: usize, bytes: &[u8]) {
    for (line, bytes) in bytes.chunks(A_LINE).enumerate() {
        let letters: String = bytes.iter().map(|&byte| if (b' '..=b'~').contains(&byte) { byte as char } else { '.' }).collect();
        println!("{:<16} {:<47}  {letters}", named(session, at + line * A_LINE), hex(bytes));
    }
}

pub fn registers(regs: &Regs) -> String {
    let value = |name: &str| format!("{}={:04X}", name.to_uppercase(), name.parse::<session::Register>().map_or(0, |register| register.get(regs)));
    let high = session::REG_NAMES.iter().take(8).any(|name| name.parse::<session::Register>().is_ok_and(|register| register.get(regs) > 0xFFFF));
    let wide = |name: &str| if high { value(&format!("e{name}")) } else { value(name) };
    let first: Vec<String> = ["ax", "bx", "cx", "dx", "si", "di", "bp", "sp"].into_iter().map(wide).collect();
    let second: Vec<String> = ["ds", "es", "ss", "cs", "ip", "flags"].into_iter().map(value).collect();
    format!("{} {}", first.join(" "), second.join(" "))
}
