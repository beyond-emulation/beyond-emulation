use super::*;

pub fn applies(args: &[String]) -> bool {
    let [_, game, card, ..] = args else { return false };
    Game::open(game).and_then(|g| g.data(&format!("cards/{card}.toml")))
        .is_ok_and(|c| c.is_some_and(|t| t.get("effect").and_then(Value::as_str) == Some("panel")))
}

fn reference(font: &Picture, c: &Table, lines: &str) -> Result<Picture> {
    let n = |k| time(c, k).map(|v| v as usize);
    let (width, height, pad, line, rule) = (n("width")?, n("height")?, n("pad")?, n("line")?, n("rule")?);
    let (cols, rows, first) = (n("cols")?, n("rows")?, n("first")?);
    let (cw, ch, advance) = (n("cw")?, n("ch")?, n("advance")?);
    let (paper, head, accent, ink) = (n("paper")? as u32, n("head")? as u32, n("accent")? as u32, n("ink")? as u32);
    if [cols, rows, width, height, cw, ch, advance].contains(&0) || font.width / cols < cw || font.height / rows < ch {
        return Err("invalid reference geometry".into());
    }
    let (fw, fh) = (font.width/cols, font.height/rows);
    let mut pixels = Vec::new();
    for y in 0..height {
        let color = if y < pad+line { head } else if y < pad+line+rule || y+rule >= height { accent } else { paper };
        pixels.extend(std::iter::repeat_n(color, width));
    }
    for (i, row) in lines.lines().enumerate() {
        let fg = if i == 0 || row.starts_with('>') { accent } else { ink };
        let top = pad + i*line + if i == 0 { 0 } else { pad+rule };
        for (j, letter) in row.trim_start_matches('>').bytes().enumerate() {
            if letter == b' ' { continue }
            let code = (letter as usize).checked_sub(first).ok_or("glyph below font")?;
            let left = pad+j*advance;
            if code >= rows*cols || left+cw > width || top+ch > height { return Err("reference does not fit".into()) }
            for y in 0..ch { for x in 0..cw {
                let mut alpha = 0;
                let mut count = 0;
                for v in y*fh/ch..(y+1)*fh/ch { for u in x*fw/cw..(x+1)*fw/cw {
                    alpha += font.pixels[(v+code/cols*fh)*font.width+u+code%cols*fw] >> 24;
                    count += 1;
                }}
                let a = alpha/count;
                let p = &mut pixels[(top+y)*width+left+x];
                let mix = |k: u32| ((((fg>>k)&255)*a + ((*p>>k)&255)*(255-a)+127)/255)<<k;
                *p = mix(16) | mix(8) | mix(0);
            }}
        }
    }
    Ok(Picture { width, height, pixels })
}

fn joined(s: &mut Session, panel: &Picture) -> Result<String> {
    let mut raw = Picture::default();
    s.picture((1,1), &mut raw);
    if raw.height != panel.height { return Err("panel and game heights differ".into()) }
    let mut bytes = Vec::with_capacity((raw.width+panel.width)*raw.height*3);
    for (left, right) in raw.pixels.chunks(raw.width).zip(panel.pixels.chunks(panel.width)) {
        for p in left.iter().chain(right) { bytes.extend_from_slice(&p.to_be_bytes()[1..]); }
    }
    Ok(sha256::hex(&bytes))
}

fn pair(g: &Game, c: &Table, case: &Table, m: &Moment, panel: Option<&Picture>, on: bool, fault: &'static str) -> Result<()> {
    let name = text(case, "name")?;
    let mut a = Side::new(g, m, c, true, on, "")?;
    a.s.machine.park()?;
    let mut b = Side::new(g, m, c, !fault.is_empty(), on, "")?;
    let end = time(case, "end")?;
    if end < 60 || end%20 != 0 { return Err("invalid panel interval".into()) }
    for ms in (0..=end+40).step_by(10) {
        b.s.machine.park()?;
        a.s.machine.wake()?;
        let mut expected = a.tick(g, c, case, ms, end)?;
        let enabled = on && (10..=end).contains(&ms);
        if let Some(p) = panel.filter(|_| enabled) {
            expected.last_mut().unwrap().paint = joined(&mut a.s, p)?;
        }
        a.s.machine.park()?;
        b.s.machine.wake()?;
        let mut actual = b.tick(g, c, case, ms, end)?;
        if !fault.is_empty() {
            let show = match fault {
                "unchanged" => false, "early" => ms <= end, "lost-on-reload" => enabled && ms < end/2,
                "stuck" => ms >= 10, "off" => ms == 10, _ => enabled
            };
            if show {
                let mut p = panel.unwrap().clone();
                match fault {
                    "neighbour" => p.pixels.rotate_right(1),
                    "one" => { let at = time(c, "witness")? as usize; *p.pixels.get_mut(at).ok_or("bad witness")? ^= 1; }
                    _ => {}
                }
                actual.last_mut().unwrap().paint = joined(&mut b.s, &p)?;
            }
        }
        let diff = expected.iter().zip(&actual).find_map(|(x,y)| x.difference(y))
            .or_else(|| (expected.len() != actual.len()).then(|| "stops".to_string()));
        if let Some(field) = diff {
            if fault.is_empty() || field != "paint" { return Err(format!("{name} on={on} {ms} ms {field}")) }
            println!("CAUGHT {fault} {name} {ms} ms {field}");
            return Ok(());
        }
    }
    if !fault.is_empty() { return Err(format!("missed {fault}")) }
    println!("PASS {name} on={on} restored={} ms", end/2);
    Ok(())
}

pub fn run(args: &[String]) -> Result<bool> {
    let [_, game, name, flags @ ..] = args else { return Err("expected game and card".into()) };
    let faults = flags == ["--faults"];
    if (!flags.is_empty() && !faults) || name.contains(['/', '\\', ':']) { return Err("invalid panel arguments".into()) }
    let g = Game::open(game)?;
    let file = format!("cards/{name}.toml");
    let c = g.data(&file)?.ok_or("missing card")?;
    let cases = c.get("case").and_then(Value::as_array).ok_or("no cases")?.iter()
        .map(|v| v.as_table().ok_or("bad case")).collect::<std::result::Result<Vec<_>, _>>()?;
    let n = cases.iter().filter(|v| !v.contains_key("lookalike")).count();
    if n < 2 || n == cases.len() || cases[0].contains_key("lookalike") { return Err("two examples and a look-alike required".into()) }
    let route = text(&c, "route")?;
    let art = text(&c, "font")?;
    let font = layer::read_art(&g, art)?;
    let mut source = [include_str!("panel.rs"),include_str!("../effects.rs")].join("").replace("\r\n", "\n");
    for path in [file.as_str(), "game.toml", "window.toml", route] {
        source += &sha256::hex(String::from_utf8_lossy(&read(&g.path(path))?).replace("\r\n", "\n").as_bytes());
    }
    source += &sha256::hex(&read(&g.path("art").join(art))?);
    let pin = sha256::hex(source.as_bytes());
    let path = g.out.join(format!("twin/{name}.sha256"));
    let checked = g.path(&format!("cards/{name}.sha256"));
    for p in [&path, &checked].into_iter().filter(|p| p.is_file()) {
        if String::from_utf8_lossy(&read(p)?).trim() != pin { return Err(format!("changed card or judge {}", p.display())) }
    }
    println!("{} {pin}", text(&c, "wish")?);
    if !faults && !checked.is_file() && !path.is_file() { return Err("run --faults first".into()) }
    for case in cases {
        let panel = if case.contains_key("lookalike") { None } else { Some(reference(&font, &c, text(case, "lines")?)?) };
        let m = {
            let mut s = g.start_with(&With { bare: true, ..With::default() })?;
            let mut script = Script::new(&String::from_utf8_lossy(&read(&g.path(route))?))?;
            s.play(&mut script, None, Some(time(case, "from")?))?;
            if let Ok(keys) = text(case, "setup") { s.play(&mut Script::new(&keys.replace(';', "\n"))?, None, None)?; }
            s.save()?
        };
        if faults {
            for fault in ["unchanged", "early", "neighbour", "one", "lost-on-reload", "stuck", "off"] {
                pair(&g, &c, case, &m, panel.as_ref(), fault != "off", fault)?;
            }
            write(&path, format!("{pin}\n").as_bytes())?;
            return Ok(true);
        }
        for on in [false,true] { pair(&g, &c, case, &m, panel.as_ref(), on, "")?; }
    }
    Ok(true)
}
