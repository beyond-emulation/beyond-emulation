fn paused_pair(g: &Game, m: &Moment, c: &Table, case: &Table, on: bool, fault: &'static str) -> Result<()> {
    let title = text(case, "name")?;
    let end = time(case, "end")?;
    let tail = time(c, "resume_ms")?;
    let dt = machine::FRAME_MS;
    if end < 60 || end % (2 * dt) != 0 || tail < 40 || tail % dt != 0 { return Err("invalid pause interval".into()); }
    let mut a = Side::new(g, m, c, true, on, "")?;
    a.s.machine.park()?;
    let mut b = Side::new(g, m, c, !fault.is_empty(), match fault {
        "unchanged" => false, "dead" => true, _ => on
    }, fault)?;
    let inject = matches!(fault, "drop-pair" | "repeat-pair");
    let (mut silence, mut resumed) = (0, 0);
    let mut frozen = None;
    for ms in (0..=end + tail).step_by(dt as usize) {
        b.s.machine.park()?;
        a.s.machine.wake()?;
        let mut reference = a.tick(g, c, case, ms, end)?;
        a.s.machine.park()?;
        b.s.machine.wake()?;
        let mut candidate = b.tick(g, c, case, ms, end)?;
        let ([want], [got]) = (reference.as_mut_slice(), candidate.as_mut_slice()) else { return Err("unexpected pause probe".into()) };
        let pairs = |elapsed| (elapsed * machine::SOUND_RATE as u64 / 1000) as usize;
        if want.paused {
            let until = pairs(a.delay);
            want.sound = vec![0; 2 * (until - silence)];
            silence = until;
        }
        if got.paused && b.model { got.sound = vec![0; 2 * (pairs(b.delay) - pairs(b.delay - dt))]; }
        if got.paused && !b.model {
            let mut picture = Picture::default();
            b.s.picture((1, 1), &mut picture);
            let view = (picture.width, picture.height, picture.pixels);
            if frozen.get_or_insert_with(|| view.clone()) != &view { return Err(format!("{title} picture moved at {ms} ms")); }
        }
        if ms >= end { resumed += want.sound.len() / 2; }
        if inject && ms == end {
            if got.sound.len() < 2 { return Err("resume has no stereo pair to alter".into()); }
            if fault == "drop-pair" { got.sound.drain(..2); } else { got.sound.splice(0..0, [got.sound[0], got.sound[1]]); }
        }
        if let Some(diff) = want.difference(got) {
            let mut detail = format!("{title} {ms} ms, machine {} ms, {diff}", b.s.now());
            if diff == "sound" {
                let i = want.sound.iter().zip(&got.sound).position(|(x,y)| x != y).unwrap_or(want.sound.len().min(got.sound.len()));
                detail += &format!(" at pair {} ({} vs {} pairs)", i/2, want.sound.len()/2, got.sound.len()/2);
            }
            if fault.is_empty() || (inject && (ms != end || diff != "sound")) || !(b.fired || fault == "unchanged") {
                return Err(format!("unexpected difference on={on} {fault} {detail}"));
            }
            println!("CAUGHT {fault} {detail}");
            return Ok(());
        }
    }
    if !fault.is_empty() { return Err(format!("missed {fault}")); }
    if on && !case.contains_key("lookalike") && a.delay != end - dt { return Err("pause duration mismatch".into()); }
    println!("PASS {title} on={on} held_ms={} silent_pairs={silence} release_and_tail_pairs={resumed} save_at={} ms", a.delay, end/2);
    Ok(())
}

pub fn grade(args: &[String]) -> Result<bool> {
    let [_, game, name, flags @ ..] = args else { return run(args) };
    let g = Game::open(game)?;
    let file = format!("cards/{name}.toml");
    let c = g.data(&file)?.ok_or("missing card")?;
    if text(&c, "effect")? != "pause" || !c.contains_key("replaces") { return run(args); }
    let faults = flags == ["--faults"];
    if (!flags.is_empty() && !faults) || name.contains(['/', '\\', ':']) { return Err("expected card and optional --faults".into()); }
    let route = text(&c, "route")?;
    let old = text(&c, "replaces")?;
    let checked = read(&g.path(&format!("cards/{name}.sha256")))?;
    let history = String::from_utf8_lossy(&checked);
    let mut source = [include_str!("effects.rs"), include_str!("pause.rs")].concat().replace("\r\n", "\n");
    for path in [file.as_str(), "game.toml", "window.toml", route] {
        source.push_str(&sha256::hex(String::from_utf8_lossy(&read(&g.path(path))?).replace("\r\n", "\n").as_bytes()));
    }
    let pin = sha256::hex(source.as_bytes());
    println!("EDITED {name} previous={old} current={pin} elapsed silence, frozen display, dropped/repeated resume pairs");
    let path = g.out.join(format!("twin/{name}.sha256"));
    let pins = history.split_whitespace().collect::<Vec<_>>();
    if pins != [old, &pin] && !(faults && pins == [old]) { return Err("unapproved pause revision".into()); }
    if path.exists() && !pins.contains(&String::from_utf8_lossy(&read(&path)?).trim()) { return Err("different local freeze".into()); }
    println!("{}", text(&c, "wish")?);
    let cases = c.get("case").and_then(Value::as_array).ok_or("missing examples")?.iter()
        .map(|v| v.as_table().ok_or("invalid example")).collect::<std::result::Result<Vec<_>, _>>()?;
    let n = cases.iter().filter(|v| !v.contains_key("lookalike")).count();
    if n < 2 || n == cases.len() || cases[0].contains_key("lookalike") { return Err("two positives and look-alike required".into()); }
    for case in cases {
        let moment = {
            let mut s = g.start_with(&With { bare: true, ..With::default() })?;
            let mut script = Script::new(&String::from_utf8_lossy(&read(&g.path(route))?))?;
            s.play(&mut script, None, Some(time(case, "from")?))?;
            if let Ok(keys) = text(case, "setup") { s.play(&mut Script::new(&keys.replace(';', "\n"))?, None, None)?; }
            if case.get("audible").and_then(Value::as_bool) == Some(true) {
                let nonzero = s.sound().iter().filter(|&&x| x != 0).count();
                if nonzero == 0 { return Err("expected sound before pause".into()); }
                println!("{nonzero} nonzero samples before pause");
            }
            s.save()?
        };
        if faults {
            for fault in ["unchanged", "early", "twice", "neighbour", "one", "dead", "drop-pair", "repeat-pair"] {
                paused_pair(&g, &moment, &c, case, fault != "dead", fault)?;
            }
            write(&path, format!("{pin}\n").as_bytes())?;
            return Ok(true);
        }
        for on in [false, true] { paused_pair(&g, &moment, &c, case, on, "")?; }
    }
    Ok(true)
}
