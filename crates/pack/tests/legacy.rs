use game::Game;
use layer::cheats;
use session::{Change, Put, Take};

struct DoubleCapital;

impl Change for DoubleCapital {
    fn name(&self) -> &str {
        "Double capital"
    }

    fn keep(&self, out: &mut Put) {
        for word in [0u64, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0] {
            out.number(word);
        }
    }

    fn restore(&mut self, _: &mut Take) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn ports_of_call_before_cheats() -> Result<(), String> {
    let game = Game::open("portsofcall")?;
    let old = {
        let mut s = game.start("")?;
        s.add(Box::new(DoubleCapital), false)?;
        s.save()?
    };
    assert!(!cheats::saved(&old));
    assert!(cheats::legacy_save(&old, &cheats::read(&game)?));
    game::offer(cheats::changes);
    let s = game.load(&old)?;
    assert!(cheats::marked(&s, "Double capital"));
    assert!(s.switches().iter().any(|(name, on)| name == "Double capital" && !on));
    assert!(cheats::saved(&s.save()?));
    Ok(())
}
