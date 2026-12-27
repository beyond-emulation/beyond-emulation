use game::{read, Game};
use machine::{sha256, RAM, VIDEO};
use session::{Halt, Picture, Script, Session};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Debug)]
struct Record {
    frames: Vec<u64>,
    points: Vec<(u64, String, String)>,
}

impl Record {
    fn frame(&mut self, s: &mut Session, p: &mut Picture) {
        let mut sum = DefaultHasher::new();
        s.picture((1, 1), p);
        (s.now(), s.clock(), s.registers(), p.width, p.height, &p.pixels, s.sound()).hash(&mut sum);
        self.frames.push(sum.finish());
    }

    fn point(&mut self, s: &Session) {
        let [ram, video] = [RAM, VIDEO].map(|area| sha256::hex(s.machine.memory(area)));
        self.points.push((s.clock(), ram, video));
    }
}

fn play(root: &Path, source: &Path) -> Result<(Record, Record)> {
    std::env::set_var("PORTKIT_STORE", root.join("store"));
    let name = std::fs::read_to_string(root.join("game.txt")).map_err(|e| e.to_string())?;
    let game = Game::open(root.join("games").join(name.trim()).to_str().ok_or("bad path")?)?;
    let window = game.data("window.toml")?.ok_or("missing window.toml")?;
    let points = &game.told["points"];
    let file = |field: &str| {
        let key = points[field].as_str().ok_or("missing points path")?;
        let path = key.strip_prefix("game:").map_or_else(|| source.join(key), |p| game.path(p));
        String::from_utf8(read(&path)?).map_err(|e| e.to_string())
    };
    let mut first = Record::default();
    let mut replay = Record::default();
    let mut picture = Picture::default();
    {
        let mut s = game.start("")?;
        s.run_up(60_000)?;
        let mut intro = Script::new(window["intro"].as_str().ok_or("missing opening")?)?;
        let limit = s.clock() + 300_000;
        while !intro.done(&s) {
            if s.clock() >= limit { return Err("opening timeout".into()); }
            if let Halt::Mark(id) = s.play(&mut intro, None, Some(1000))? {
                if id != "show" { break; }
                s.picture((1, 1), &mut picture);
            }
        }
        for _ in 0..60 {
            for _ in 0..1000 / session::FRAME_MS {
                s.advance()?;
                first.frame(&mut s, &mut picture);
            }
            first.point(&s);
        }
        if layer::cheats::saved(&s.save()?) { return Err("marked opening".into()); }
    }
    let mut keys = Script::new(&file("keys")?)?;
    let mut s = game.start(points["start"].as_str().ok_or("missing start")?)?;
    for line in file("expected")?.lines().filter(|s| !s.trim().is_empty()) {
        let ms = line.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).ok_or("bad point")? * 1000;
        while s.now() < ms {
            keys.step(&mut s)?;
            s.advance()?;
        }
        replay.point(&s);
        replay.frame(&mut s, &mut picture);
    }
    if layer::cheats::saved(&s.save()?) { return Err("marked replay".into()); }
    Ok((first, replay))
}

fn record(folder: &str) -> Result<()> {
    game::offer(layer::changes);
    game::offer(rewrite::changes);
    game::offer(voice::changes);
    game::offer(names::changes);
    game::offer(wish::changes);
    game::offer(layer::cheats::changes);
    let source = game::store();
    let (opening, points) = play(Path::new(folder), &source)?;
    if points.points.is_empty() { return Err("no recorded points".into()); }
    println!("{} opening frames and {} recorded points", opening.frames.len(), points.points.len());
    println!("{opening:?}\n{points:?}");
    Ok(())
}

fn isolated(folder: &str) -> Result<String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let output = Command::new(exe).creation_flags(0x08000000).args(["--record", folder])
        .output().map_err(|e| format!("cannot start comparison: {e}"))?;
    if !output.status.success() {
        return Err(format!("{folder}: {} {}", output.status, String::from_utf8_lossy(&output.stderr)));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [old, new] = args.as_slice() else {
        println!("compare_installs OLD_INSTALLED NEW_INSTALLED");
        return Ok(());
    };
    if old == "--record" { return record(new); }
    println!("Cheats off. Comparing first minute and recorded points at installed defaults.");
    let original = isolated(old)?;
    let current = isolated(new)?;
    if original != current {
        return Err("opening or recorded points differ".into());
    }
    println!("PASS {} equal, including picture, sound and registers. RAM and video equal every second of the opening and at every point.", original.lines().next().ok_or("empty comparison")?);
    Ok(())
}
