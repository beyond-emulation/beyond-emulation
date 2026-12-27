use crate::ledger::{BY_GAME, BY_MACHINE, BY_OURS, BY_SERVICE, NO_MIN};
use crate::union::{Total, Union};
use game::Game;
use session::Picture;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

const REACH: u32 = 4;
const LOOK_BACK: usize = 16;
const ACROSS: usize = 1024;
const HEAD: usize = 150;
const GAP_ROWS: usize = 3;
const KINDS: [&str; 3] = ["loaded from the disk and only read", "set by the game, never changed twice in one stretch", "living: changed at least twice in one stretch"];
const DISK: u32 = 0x3C5AA0;
const ONCE: u32 = 0x8C8C8C;
const LIVING: u32 = 0xE65A28;
const TABLED: u32 = 0xE6C83C;
const NAMED: u32 = 0x3CC85A;
const LAWED: u32 = 0xFFFFFF;
const INK: u32 = 0xE0E0E0;

pub struct Cluster {
    pub first: u32,
    pub last: u32,
    pub bytes: u32,
    pub kind: usize,
    pub changes: u64,
    pub carries: u64,
    pub named: u32,
    pub tabled: u32,
    pub lawed: u32,
    pub names: BTreeSet<u32>,
    pub writers: BTreeSet<u32>,
    pub place: u32,
}

pub fn kind(total: &Total) -> usize {
    if total.most >= 2 {
        2
    } else if total.flags & (BY_GAME | BY_MACHINE | BY_OURS | BY_SERVICE) == BY_SERVICE {
        0
    } else {
        1
    }
}

fn together(one: &Total, other: &Total) -> bool {
    one.mins.iter().zip(other.mins).any(|(mine, theirs)| *mine == theirs && theirs != NO_MIN)
}

pub fn clusters(union: &Union, bytes: &BTreeMap<u32, Total>, lawed: &BTreeSet<u32>) -> Vec<Cluster> {
    let mut all: Vec<Cluster> = Vec::new();
    let mut living: Vec<&Total> = Vec::new();
    let mut last = None;
    for (&at, total) in bytes {
        let kind = kind(total);
        let near = last.is_some_and(|last| at - last <= REACH);
        let joins = near && (kind != 2 || living.is_empty() || living.iter().rev().take(LOOK_BACK).any(|one| together(one, total)));
        if !joins {
            living.clear();
            all.push(Cluster { first: at, last: at, bytes: 0, kind, changes: 0, carries: 0, named: 0, tabled: 0, lawed: 0, names: BTreeSet::new(), writers: BTreeSet::new(), place: total.place });
        }
        if kind == 2 {
            living.push(total);
        }
        last = Some(at);
        let open = all.last_mut().unwrap();
        open.last = at;
        open.bytes += 1;
        open.kind = open.kind.max(kind);
        open.changes += total.changes;
        open.carries += total.carries;
        let name = union.told(total.name);
        open.named += (!name.is_empty() && !name.starts_with('~')) as u32;
        open.tabled += name.starts_with('~') as u32;
        open.lawed += lawed.contains(&at) as u32;
        if total.name != 0 {
            open.names.insert(total.name);
        }
        open.writers.extend(total.writers.iter().copied());
    }
    all
}

fn part_of(writer: &str) -> &str {
    if writer.contains(":int") {
        return "a file read";
    }
    writer.split(['+', ':']).next().unwrap_or(writer)
}

pub fn by_part(union: &Union, bytes: &BTreeMap<u32, Total>) -> Vec<(String, u64, u64)> {
    let mut parts: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for total in bytes.values().filter(|total| kind(total) == 2) {
        let mut names: Vec<&str> = total.writers.iter().map(|&writer| part_of(union.told(writer))).collect();
        names.sort();
        names.dedup();
        let entry = parts.entry(names.join(" and ")).or_default();
        entry.0 += 1;
        entry.1 += total.changes;
    }
    let mut parts: Vec<(String, u64, u64)> = parts.into_iter().map(|(part, (bytes, changes))| (part, bytes, changes)).collect();
    parts.sort_by_key(|part| std::cmp::Reverse(part.1));
    parts
}

fn where_is(union: &Union, cluster: &Cluster) -> String {
    match union.told(cluster.place) {
        "" => format!("@{:05X}", cluster.first),
        place => place.to_string(),
    }
}

fn line(union: &Union, cluster: &Cluster) -> String {
    let mut names: Vec<&str> = cluster.names.iter().map(|&name| union.told(name)).collect();
    names.sort();
    let mut shown = names.iter().take(6).copied().collect::<Vec<_>>().join(",");
    if names.len() > 6 {
        write!(shown, ",+{}", names.len() - 6).unwrap();
    }
    let writers: Vec<&str> = cluster.writers.iter().take(4).map(|&writer| union.told(writer)).collect();
    format!(
        "{} {} bytes, {}, {} changes in {} carries, named {} tabled {} lawed {}, names [{}], written by [{}{}]",
        where_is(union, cluster),
        cluster.bytes,
        ["disk", "once", "living"][cluster.kind],
        cluster.changes,
        cluster.carries,
        cluster.named,
        cluster.tabled,
        cluster.lawed,
        shown,
        writers.join(","),
        if cluster.writers.len() > 4 { format!(",+{}", cluster.writers.len() - 4) } else { String::new() }
    )
}

const GLYPHS: &[(char, u16)] = &[
    ('A', 0b010_101_111_101_101), ('B', 0b110_101_110_101_110), ('C', 0b011_100_100_100_011), ('D', 0b110_101_101_101_110), ('E', 0b111_100_110_100_111), ('F', 0b111_100_110_100_100),
    ('G', 0b011_100_101_101_011), ('H', 0b101_101_111_101_101), ('I', 0b111_010_010_010_111), ('J', 0b001_001_001_101_010), ('K', 0b101_101_110_101_101), ('L', 0b100_100_100_100_111),
    ('M', 0b101_111_101_101_101), ('N', 0b111_101_101_101_101), ('O', 0b010_101_101_101_010), ('P', 0b110_101_110_100_100), ('Q', 0b010_101_101_110_011), ('R', 0b110_101_110_101_101),
    ('S', 0b011_100_010_001_110), ('T', 0b111_010_010_010_010), ('U', 0b101_101_101_101_111), ('V', 0b101_101_101_101_010), ('W', 0b101_101_101_111_101), ('X', 0b101_101_010_101_101),
    ('Y', 0b101_101_010_010_010), ('Z', 0b111_001_010_100_111), ('0', 0b111_101_101_101_111), ('1', 0b010_110_010_010_111), ('2', 0b110_001_010_100_111), ('3', 0b110_001_010_001_110),
    ('4', 0b101_101_111_001_001), ('5', 0b111_100_110_001_110), ('6', 0b011_100_111_101_111), ('7', 0b111_001_010_010_010), ('8', 0b111_101_111_101_111), ('9', 0b111_101_111_001_110),
    ('.', 0b000_000_000_000_010), (',', 0b000_000_000_010_100), ('%', 0b101_001_010_100_101), (':', 0b000_010_000_010_000), ('-', 0b000_000_111_000_000),
];

fn write_on(picture: &mut Picture, x: usize, y: usize, scale: usize, colour: u32, text: &str) {
    for (n, letter) in text.chars().enumerate() {
        let Some(glyph) = GLYPHS.iter().find(|glyph| glyph.0 == letter.to_ascii_uppercase()) else { continue };
        for bit in 0..15 {
            if glyph.1 >> (14 - bit) & 1 == 1 {
                for dot in 0..scale * scale {
                    let (dx, dy) = (x + n * 4 * scale + bit % 3 * scale + dot % scale, y + bit / 3 * scale + dot / scale);
                    if dx < picture.width && dy < picture.height {
                        picture.pixels[dy * picture.width + dx] = colour;
                    }
                }
            }
        }
    }
}

fn swatch(picture: &mut Picture, x: usize, y: usize, colour: u32, text: &str) {
    for dot in 0..14 * 14 {
        picture.pixels[(y + dot / 14) * picture.width + x + dot % 14] = colour;
    }
    write_on(picture, x + 22, y + 2, 2, INK, text);
}

fn colour(union: &Union, at: u32, total: &Total, lawed: &BTreeSet<u32>) -> u32 {
    let name = union.told(total.name);
    if lawed.contains(&at) {
        LAWED
    } else if !name.is_empty() && !name.starts_with('~') {
        NAMED
    } else if name.starts_with('~') {
        TABLED
    } else {
        [DISK, ONCE, LIVING][kind(total)]
    }
}

pub fn draw(union: &Union, bytes: &BTreeMap<u32, Total>, lawed: &BTreeSet<u32>, title: &str, lines: &[String]) -> Picture {
    let low: Vec<(u32, &Total)> = bytes.iter().filter(|(&at, _)| at < 0x11_0000).map(|(&at, total)| (at, total)).collect();
    let mut rows: BTreeMap<usize, usize> = BTreeMap::new();
    let (mut next, mut before) = (HEAD, None);
    for (at, _) in &low {
        let row = *at as usize / ACROSS;
        if before != Some(row) {
            if before.is_some_and(|before| row > before + 1) {
                next += GAP_ROWS;
            }
            rows.insert(row, next);
            next += 1;
            before = Some(row);
        }
    }
    let mut picture = Picture { width: ACROSS, height: next + 4, pixels: Vec::new() };
    picture.pixels = vec![0x101418; picture.width * picture.height];
    write_on(&mut picture, 10, 8, 4, 0xFFFFFF, title);
    for (n, line) in lines.iter().enumerate() {
        write_on(&mut picture, 10, 36 + n * 16, 2, INK, line);
    }
    let legend = [(LAWED, "UNDER A LAW"), (NAMED, "HAS A NAME"), (TABLED, "IN A KNOWN TABLE"), (LIVING, "LIVING, NOT UNDERSTOOD"), (ONCE, "SET ONCE"), (DISK, "LOADED FROM THE DISK")];
    for (n, (colour, text)) in legend.iter().enumerate() {
        swatch(&mut picture, 10 + n % 3 * 330, HEAD - 44 + n / 3 * 20, *colour, text);
    }
    for (at, total) in low {
        let (x, y) = (at as usize % ACROSS, rows[&(at as usize / ACROSS)]);
        picture.pixels[y * ACROSS + x] = colour(union, at, total, lawed);
    }
    picture
}

pub fn looked(union: &Union) -> Result<(), String> {
    let looks: u64 = union.plays.iter().map(|play| play.looks).sum();
    let passes: u64 = union.plays.iter().map(|play| play.steps[0]).sum();
    println!("{} plays, {looks} looks for a key, {passes} passes of the game's loop", union.plays.len());
    println!("a pass ends when the game looks at the world (a look for a key, a port read, memory the clock or keyboard interrupt wrote) from a chain of routines and at a thing it has already looked at in this pass");
    let mut chains: Vec<_> = union.chains.iter().collect();
    chains.sort_by_key(|chain| std::cmp::Reverse(chain.1.looks));
    for (chain, looked) in chains.iter().take(16) {
        println!("{:>12} looks {:>12} ends of a pass  {chain}", looked.looks, looked.cuts);
    }
    println!("{} chains in all", chains.len());
    Ok(())
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn percent(part: u64, whole: u64) -> String {
    format!("{:.2}%", 100.0 * part as f64 / whole.max(1) as f64)
}

pub fn score(game: &Game, union: &Union, folder: &Path, lawed: &BTreeSet<u32>, keep: bool) -> Result<(), String> {
    let title = game.told.get("title").and_then(|title| title.as_str()).unwrap_or(&game.name).to_string();
    let seconds: u64 = union.plays.iter().map(|play| play.ms).sum::<u64>() / 1000;
    let apart = union.plays.iter().filter(|play| play.reached == "apart").count();
    let mut text = String::new();
    writeln!(text, "{title}: {} plays, {} s of play, {} looks for a key, {} passes of the game's loop, {} events heard; saves equal to the kept ones in {}, apart in {apart}", union.plays.len(), thousands(seconds), thousands(union.plays.iter().map(|play| play.looks).sum()), thousands(union.plays.iter().map(|play| play.steps[0]).sum()), thousands(union.plays.iter().map(|play| play.events).sum()), union.plays.iter().filter(|play| play.reached == "equal").count()).unwrap();
    let side = &union.sides[0];
    let all = clusters(union, &side[0], lawed);
    let other = union.sides[1][0].len();
    let count = |kind: usize| all.iter().filter(|cluster| cluster.kind == kind).map(|cluster| cluster.bytes as u64).sum::<u64>();
    let groups = |kind: usize| all.iter().filter(|cluster| cluster.kind == kind).count();
    let total = side[0].len() as u64;
    let named: u64 = all.iter().map(|cluster| cluster.named as u64).sum();
    let tabled: u64 = all.iter().map(|cluster| cluster.tabled as u64).sum();
    let under: u64 = all.iter().map(|cluster| cluster.lawed as u64).sum();
    let living_named: u64 = all.iter().filter(|cluster| cluster.kind == 2).map(|cluster| cluster.named as u64).sum();
    let living_under: u64 = all.iter().filter(|cluster| cluster.kind == 2).map(|cluster| cluster.lawed as u64).sum();
    let changes: u64 = side[0].values().map(|one| one.changes).sum();
    let changes_named: u64 = side[0].values().filter(|one| one.name != 0 && !union.told(one.name).starts_with('~')).map(|one| one.changes).sum();
    let changes_under: u64 = side[0].iter().filter(|(at, _)| lawed.contains(at)).map(|(_, one)| one.changes).sum();
    writeln!(text, "remembered (written in one pass of the loop, read in a later one before written again): {} bytes of memory in {} clusters; cut at every look instead: {}; picture memory read back: {} bytes", thousands(total), thousands(all.len() as u64), thousands(other as u64), side[1].len()).unwrap();
    for kind in 0..3 {
        writeln!(text, "  {}: {} bytes; clusters of that kind: {} with {} bytes", KINDS[kind], thousands(side[0].values().filter(|total| self::kind(total) == kind).count() as u64), thousands(groups(kind) as u64), thousands(count(kind))).unwrap();
    }
    writeln!(text, "  with a name: {} bytes ({} of all, {} of the living); inside a table whose shape is known: {} more", thousands(named), percent(named, total), percent(living_named, count(2)), thousands(tabled)).unwrap();
    writeln!(text, "  under a law: {} bytes ({} of all, {} of the living)", thousands(under), percent(under, total), percent(living_under, count(2))).unwrap();
    writeln!(text, "  changes of what is remembered: {}; in bytes with a name {} ({}); in bytes under a law {} ({})", thousands(changes), thousands(changes_named), percent(changes_named, changes), thousands(changes_under), percent(changes_under, changes)).unwrap();
    let sizes = [1u32, 2, 16, 256, 4096, u32::MAX];
    for kind in 0..3 {
        let mut shown = format!("  clusters, {}:", ["disk", "once", "living"][kind]);
        for pair in sizes.windows(2) {
            let these: Vec<&Cluster> = all.iter().filter(|cluster| cluster.kind == kind && cluster.bytes >= pair[0] && cluster.bytes < pair[1]).collect();
            write!(shown, " {}{} bytes: {} ({} bytes);", pair[0], if pair[1] == u32::MAX { " and more".to_string() } else { format!(" to {}", pair[1] - 1) }, these.len(), thousands(these.iter().map(|cluster| cluster.bytes as u64).sum())).unwrap();
        }
        writeln!(text, "{shown}").unwrap();
    }
    writeln!(text, "  the living bytes by the parts of the program that write them:").unwrap();
    for (part, bytes, changes) in by_part(union, &side[0]).iter().take(14) {
        writeln!(text, "    {}: {} bytes, {} changes", part, thousands(*bytes), thousands(*changes)).unwrap();
    }
    print!("{text}");
    let mut largest: Vec<&Cluster> = all.iter().filter(|cluster| cluster.kind == 2).collect();
    largest.sort_by_key(|cluster| std::cmp::Reverse(cluster.bytes));
    println!("the largest living clusters:");
    for cluster in largest.iter().take(12) {
        println!("  {}", line(union, cluster));
    }
    println!("the clusters with a name:");
    for cluster in all.iter().filter(|cluster| cluster.named > 0) {
        println!("  {}", line(union, cluster));
    }
    let mut listing = text.clone();
    for cluster in &all {
        writeln!(listing, "{}", line(union, cluster)).unwrap();
    }
    game::write(&folder.join("clusters.txt"), listing.as_bytes())?;
    let lines = vec![
        format!("{} BYTES REMEMBERED OVER {} S OF PLAY IN {} CLUSTERS", thousands(total), thousands(seconds), thousands(all.len() as u64)),
        format!("LIVING {}, SET ONCE {}, LOADED FROM THE DISK {}", thousands(count(2)), thousands(count(1)), thousands(count(0))),
        format!("WITH A NAME {} BYTES: {} OF ALL, {} OF THE LIVING. UNDER A LAW {} BYTES: {} OF THE LIVING", thousands(named), percent(named, total), percent(living_named, count(2)), thousands(under), percent(living_under, count(2))),
        "ONE DOT IS ONE BYTE OF MEMORY, 1024 IN A ROW, EMPTY ROWS LEFT OUT. BLACK: NOT REMEMBERED".to_string(),
    ];
    let picture = draw(union, &side[0], lawed, &format!("{title}: WHAT THE GAME REMEMBERS"), &lines);
    game::keep_picture(&folder.join("memory.png"), &picture)?;
    println!("clusters: {}", folder.join("clusters.txt").display());
    println!("picture: {}", folder.join("memory.png").display());
    if keep {
        let mut kept = text;
        writeln!(kept, "clusters of 16 bytes and more, and all with a name:").unwrap();
        for cluster in all.iter().filter(|cluster| cluster.bytes >= 16 || cluster.named > 0) {
            writeln!(kept, "{}", line(union, cluster)).unwrap();
        }
        game::write(&game.path("exam/whole.txt"), kept.as_bytes())?;
        game::keep_picture(&game.path("exam/memory.png"), &picture)?;
    }
    Ok(())
}
