use crate::tape::Tape;
use session::{Area, Event, Kind};

pub fn site(tape: &Tape, event: &Event) -> String {
    let at = event.at;
    match (event.kind, event.area) {
        (Kind::Call | Kind::Back, _) => format!("{at:02X}"),
        (_, Area::Picture) => format!("picture@{at:05X}"),
        (_, Area::Port) => format!("port@{at:03X}"),
        (_, Area::Void) => format!("nothing@{at:05X}"),
        _ => tape.place_of(event).map_or_else(|| format!("@{at:05X}"), |place| place.to_string()),
    }
}

pub fn line(tape: &Tape, event: &Event) -> String {
    let value = match event.kind {
        Kind::Read | Kind::Write | Kind::In | Kind::Out => format!("/{} = {:0width$X}", event.bytes, event.value, width = event.bytes as usize * 2),
        Kind::Call | Kind::Back => format!(" AX={:04X}", event.value),
        Kind::Enter | Kind::Leave => format!(" stack @{:05X}", event.value),
        Kind::Run => String::new(),
    };
    let script = tape.script(event).map_or(String::new(), |place| format!("  script {place}"));
    let who = tape.who(event);
    format!("{}  {} ms +{}  look {}  {} {}{value}  by {who}{script}", event.number, event.ms, event.cycle, event.step, event.kind.word(), site(tape, event))
}
