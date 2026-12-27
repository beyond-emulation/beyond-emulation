use super::{inspect, kit, Game};

pub fn card_name(name: &str) -> bool {
    name.starts_with("cheat-") && name.len() > 6 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn proof(args: &[String]) -> Option<i32> {
    let [cmd, name, rest @ ..] = args else { return None };
    match cmd.as_str() {
        "run" if rest.iter().any(|s| s == "--points") => println!("Cheats off for recorded points."),
        "judge" => println!("Cheats off for the port check."),
        "twin" => {
            let [card, flags @ ..] = rest else { return None };
            if !flags.is_empty() && flags != ["--faults"] {
                return None;
            }
            let game = Game::open(name).ok()?;
            if card_name(card) {
                return Some(match kit(&game).and_then(|k| inspect(&k, &game, None, card)) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("cheat card: {e}");
                        1
                    }
                });
            }
            if card.contains(['/', '\\', ':']) {
                return None;
            }
            let data = game.data(&format!("cards/{card}.toml")).ok()??;
            if data.get("effect").and_then(|v| v.as_str()) == Some("number") {
                game::offer(layer::cheats::changes);
                println!("Value experiment only. This does not count toward port quality.");
            } else if data.contains_key("credit") && data.contains_key("rule") {
                println!("Payment experiment only. This does not count toward port quality.");
            } else {
                println!("Cheats off for the port card.");
            }
        }
        _ => {}
    }
    None
}
