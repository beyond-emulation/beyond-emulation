mod args;
mod chart;
mod drive;
mod effects {
    include!("effects.rs");
    include!("pause.rs");
    pub mod panel;
}
mod lending;
mod plays;
mod points;
mod spot;

const USE: &str = "port COMMAND GAME ...
  install GAME [--to FOLDER] [--without NAME]... [--check | --picture | --check-save CARD | --check-cheat cheat-NAME]
  start GAME [HOW] [--file NAME=FILE].. [--keys FILE] [--press \"LINE; LINE\"] [--ms N] [--picture FILE] [--bare] [--within MS]
  run GAME [--ms N] [--keys FILE] [--press \"LINE; LINE\"] [--picture FILE]
  run GAME --points [--tape FILE]
  run GAME --record-points SEC,SEC,... --keys FILE
  save GAME NAME
  load GAME NAME [--picture FILE]
  stop GAME PLACE.. [--places FILE] [--within MS] [--pass N] [--keys FILE] [--press \"LINE; LINE\"] [--picture FILE]
  read GAME [WHAT..]
  read GAME --fingerprint NAME
  chart GAME [NAME] [--file FILE] [--quiet]
  write GAME WHERE=HEXBYTES.. REGISTER=HEX..
  trace GAME PLACE.. [--places FILE] [--ms N] [--lines N] [--keys FILE] [--press \"LINE; LINE\"] [--picture FILE]
PLACE: PART:SEG:OFF or PART+OFFSET in hex. WHERE: PLACE, DS:SI+4, @ADDRESS. WHAT: WHERE/BYTES or a register; without it all registers.";

fn told(result: Result<bool, String>) -> i32 {
    match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(why) => {
            eprintln!("port: {why}");
            2
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    game::offer(layer::changes);
    game::offer(pack::routines);
    game::offer(names::changes);
    game::offer(wish::changes);
    game::offer(picture::changes);
    game::set_book_sink(book::record);
    if let Some(code) = pack::proof(&args) { std::process::exit(code); }
    let code = match args.first().map(String::as_str) {
        Some("start") => told(drive::start(&args)),
        Some("run") => told(drive::run(&args)),
        Some("save") => told(drive::save(&args)),
        Some("load") => told(drive::load(&args)),
        Some("stop") => told(drive::stop(&args)),
        Some("read") => told(drive::read(&args)),
        Some("write") => told(drive::write(&args)),
        Some("chart") => told(chart::command(&args)),
        Some("trace") => told(drive::trace(&args)),
        Some("play" | "window") => window::command(&args),
        Some("change") => layer::command(&args),
        Some("twin") if twin::counts_passes(&args) => twin::command(&args),
        Some("twin") if lending::is_card(&args) => told(lending::twin(&args)),
        Some("twin") if effects::panel::applies(&args) => told(effects::panel::run(&args)),
        Some("twin") if effects::applies(&args) => told(effects::grade(&args)),
        Some("twin" | "judge") => twin::command(&args),
        Some("find") => find::command(&args),
        Some("play-auto") => player::command(&args),
        Some("install") => pack::command(&args),
        Some("rewrite") => rewrite::command(&args),
        Some("book" | "price") => book::command(&args),
        Some("tape") => tape::command(&args),
        Some("voice") => voice::command(&args),
        Some("picture") => picture::command(&args),
        Some("names" | "lengthen") => names::command(&args),
        Some("exam") => exam::command(&args),
        Some("make") => maker::command(&args),
        Some("wish") => wish::command(&args),
        _ => {
            println!("{USE}");
            2
        }
    };
    std::process::exit(code);
}
