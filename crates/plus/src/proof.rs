use super::*;

fn number(name: &str, usual: i32) -> i32 {
    std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(usual)
}

fn save(file: &std::path::Path, picture: &Picture) {
    let (wide, high) = (picture.width as i32, picture.height as i32);
    let mut out = b"BM".to_vec();
    for part in [54 + wide * high * 4, 0, 54, 40, wide, -high, 1 | 32 << 16, 0, wide * high * 4, 0, 0, 0, 0] {
        out.extend(part.to_le_bytes());
    }
    out.extend(picture.pixels.iter().flat_map(|dot| dot.to_le_bytes()));
    std::fs::write(file, out).unwrap();
}

#[test]
#[ignore = "draws the tabs into the folder PLUS_PROOF names"]
fn tabs_as_pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("PLUS_PROOF").expect("PLUS_PROOF names a folder"));
    let mut guide = Guide::default();
    guide.kept = folder.join("plus.toml");
    guide.spells = Arc::new(std::env::var_os("PLUS_SPELLS").map(|file| crate::spells::read(file.as_ref())).unwrap_or_default());
    let mut page = Page::new(null_mut(), opened("Proof"), Arc::new(Told::default()), guide, Arc::default(), false);
    page.unit = number("PLUS_UNIT", 144);
    page.room = RECT { left: 0, top: 0, right: number("PLUS_WIDE", 1170), bottom: number("PLUS_HIGH", 1323) };
    page.kept.text = number("PLUS_TEXT", USUAL);
    page.now.here = "The maze".into();
    page.charts();
    let shot = |page: &mut Page, name: &str| {
        for _ in 0..2 {
            page.stale = true;
            page.draw();
        }
        save(&folder.join(format!("{name}.bmp")), &page.canvas.as_ref().unwrap().picture());
    };
    for tab in [Tab::Map, Tab::Party, Tab::Journal, Tab::Spells, Tab::Options] {
        page.kept.tab = Some(tab);
        page.is_optional = tab == Tab::Options;
        shot(&mut page, tab.name());
    }
    page.now.keys = ["i  Inspect a member", "e  Equip the party", "r  Reorder the party", "enter  Leave the camp", "up up  Forward"].iter().flat_map(|line| crate::keys::rows(line)).collect();
    page.act(Act::Tab(Tab::Keys));
    page.over = Some(Act::Press(machine::key_number("e").unwrap()));
    shot(&mut page, "Controls");
    page.link.is_out.store(true, Ordering::Relaxed);
    page.act(Act::Tab(Tab::Map));
    shot(&mut page, "Gone");
    page.link.is_out.store(false, Ordering::Relaxed);
    page.act(Act::Tab(Tab::Map));
    let Some(entry) = page.atlas.chart.as_ref().unwrap().journal.iter().rev().find(|entry| entry.level != chart::TOWN).cloned() else { return };
    page.over = Some(Act::Square(entry.x, entry.y));
    shot(&mut page, "Tip");
    page.act(Act::Square(entry.x, entry.y));
    page.over = None;
    shot(&mut page, "Opened");
    page.act(Act::Entry(entry.number));
    page.over = Some(Act::Line(6));
    shot(&mut page, "Shown");
}
