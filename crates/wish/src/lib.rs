use game::{Game, Offered};

pub fn command(_args: &[String]) -> i32 {
    eprintln!("port: this part is not built yet");
    2
}

pub fn changes(_game: &Game) -> Result<Offered, String> {
    Ok(Vec::new())
}
