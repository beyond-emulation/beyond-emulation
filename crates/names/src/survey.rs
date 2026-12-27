use super::*;
use session::Script;

#[derive(Deserialize)]
struct Plan {
    description: String,
    #[serde(default)]
    script: String,
    #[serde(default)]
    panel: String,
    #[serde(default)]
    group: Vec<Group>,
    scene: Vec<Scene>,
    test: Vec<Test>,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    fields: Vec<String>,
}

#[derive(Deserialize)]
struct Scene {
    id: String,
    at: Option<u64>,
    until: Option<u64>,
    from: Option<String>,
    #[serde(default)]
    prepare: String,
    #[serde(default)]
    press: String,
    #[serde(default)]
    read: String,
}

#[derive(Deserialize)]
struct Test {
    name: String,
    scene: String,
    kind: String,
    value: String,
    new: String,
    patch: [usize; 4],
    donor: Option<[usize; 2]>,
    other: Option<String>,
    near: Option<String>,
    within: Option<usize>,
    #[serde(default)]
    width: usize,
    #[serde(default)]
    prefix: String,
    reference: Option<String>,
    sample: Option<String>,
    #[serde(default)]
    linked: Vec<String>,
    scale: Option<u32>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
}

struct Stop {
    before: Moment,
    ram: Vec<u8>,
    pic: Picture,
    said: String,
}

#[derive(Serialize)]
struct Evidence {
    place: String,
    width: usize,
    kind: String,
    scale: Option<u32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    labels: BTreeMap<String, String>,
    before: String,
    predicted: String,
    patch: [usize; 4],
    changed: usize,
    control: String,
    control_pixels: usize,
    control_match: usize,
    moment: String,
    candidates: usize,
    rejected: usize,
}

fn play(s: &mut Session, script: &str) -> Result<()> {
    let mut keys = Script::new(&script.replace(';', "\n"))?;
    while !keys.done(s) {
        let halt = s.play(&mut keys, None, None)?;
        if matches!(halt, session::Halt::End) {
            break;
        }
    }
    Ok(())
}

fn draw(s: &mut Session, scene: &Scene, keys: &str, reader: Option<&Place>) -> Result<String> {
    if !scene.read.is_empty() {
        return scenes::say(
            s,
            reader.ok_or("no letter stream")?,
            &scene.read,
            scene.until.ok_or("supply reading time")?,
        );
    }
    if let Some(until) = scene.until {
        let mut script = Script::new(keys)?;
        s.play(
            &mut script,
            None,
            Some(
                until
                    .checked_sub(s.clock())
                    .ok_or("scene ends before start")?,
            ),
        )?;
    }
    play(s, &scene.press)?;
    Ok(String::new())
}

fn collect(
    game: &Game,
    s: &mut Session,
    plan: &Plan,
    keys: &str,
    reader: Option<&Place>,
) -> Result<BTreeMap<String, Stop>> {
    let mut stops = BTreeMap::new();
    let mut script = Script::new(keys)?;
    for scene in &plan.scene {
        let id = &scene.id;
        if let Some(from) = &scene.from {
            s.load(&game.moment(from)?)?
        }
        if let Some(at) = scene.at {
            s.play(
                &mut script,
                None,
                Some(at.checked_sub(s.clock()).ok_or("scenes out of order")?),
            )?;
        }
        play(s, &scene.prepare)?;
        let before = s.save()?;
        game.keep(&format!("names-{id}-before"), &before)?;
        game::keep_picture(&game.out.join(format!("names-{id}-before.png")), &s.dots())?;
        let ram = s.machine.memory(RAM)[..0xa0000].to_vec();
        let said = draw(s, scene, keys, reader)?;
        let pic = s.dots();
        game.keep(&format!("names-{id}"), &s.save()?)?;
        game::keep_picture(&game.out.join(format!("names-{id}.png")), &pic)?;
        println!(
            "captured {id} at {} ms {}",
            s.clock(),
            said.chars().take(105).collect::<String>()
        );
        if scene.at.is_some() {
            s.load(&before)?
        }
        stops.insert(
            id.clone(),
            Stop {
                before,
                ram,
                pic,
                said,
            },
        );
    }
    Ok(stops)
}

pub fn crop(pic: &Picture, [x, y, w, h]: [usize; 4]) -> Result<Vec<u32>> {
    if x + w > pic.width || y + h > pic.height || w == 0 || h == 0 {
        return Err("bad prediction patch".into());
    }
    Ok((y..y + h)
        .flat_map(|j| {
            pic.pixels[j * pic.width + x..j * pic.width + x + w]
                .iter()
                .copied()
        })
        .collect())
}

fn matches_at(mem: &[u8], value: &[u8]) -> Vec<usize> {
    mem.windows(value.len())
        .enumerate()
        .filter_map(|(i, w)| (w == value).then_some(i))
        .collect()
}

fn location(s: &Session, i: usize) -> Option<Place> {
    s.parts().place_of(i as u32).or_else(|| {
        let p = s
            .parts()
            .loaded()
            .iter()
            .filter(|p| p.base as usize <= i)
            .max_by_key(|p| p.base)?;
        Some(Place::new(s.parts().name(p), i as u32 - p.base))
    })
}

fn number(value: &str, width: usize) -> Result<Vec<u8>> {
    if !(1..=4).contains(&width) {
        return Err("supply byte width".into());
    }
    let n = value
        .parse::<u32>()
        .map_err(|_| format!("invalid number {value}"))?;
    if width < 4 && n >= (1u32 << (8 * width)) {
        return Err("value exceeds field width".into());
    }
    Ok(n.to_le_bytes()[..width].to_vec())
}

fn encode(t: &Test, value: &str) -> Result<Vec<u8>> {
    match t.kind.as_str() {
        "uint" => number(value, t.width),
        "ascii" => Ok(value.as_bytes().to_vec()),
        "pascal" => Ok(std::iter::once(value.len() as u8)
            .chain(value.bytes())
            .collect()),
        _ => Err(format!("unknown kind {}", t.kind)),
    }
}

struct Run<'a> {
    plan: &'a Plan,
    keys: &'a str,
    reader: Option<&'a Place>,
    stops: &'a BTreeMap<String, Stop>,
    found: BTreeMap<String, usize>,
}

impl Run<'_> {
    fn chain(
        &self,
        s: &mut Session,
        t: &Test,
        scene: &Scene,
        base: &Stop,
        root: usize,
    ) -> Result<(usize, Evidence)> {
        let other = t
            .other
            .as_ref()
            .and_then(|id| self.stops.get(id))
            .ok_or("need empty list")?;
        let member = *self
            .found
            .get(t.near.as_ref().ok_or("need member label")?)
            .ok_or("unverified member")?;
        let expected = crop(&other.pic, t.patch)?;
        let pre = crop(&base.pic, t.patch)?;
        let changed = pre.iter().zip(&expected).filter(|(a, b)| a != b).count();
        if changed == 0 {
            return Err("same counter patch".into());
        }
        let ptr = |i: usize| {
            session::linear(
                u16::from_le_bytes([base.ram[i + 2], base.ram[i + 3]]),
                u16::from_le_bytes([base.ram[i], base.ram[i + 1]]),
            )
        };
        let within = t.within.ok_or("need member extent")?;
        let candidates = (root..=base.ram.len() - 4)
            .filter(|&i| {
                let p = ptr(i);
                p >= root
                    && p + 4 <= member
                    && member - p <= within
                    && base.ram[p..p + 4] == [0; 4]
                    && other.ram[i..i + 4] == [0; 4]
            })
            .collect::<Vec<_>>();
        println!("{} {} candidate list heads", t.name, candidates.len());
        if candidates.len() > 128 {
            return Err("ambiguous head".into());
        }
        let mut hits = Vec::new();
        for &i in &candidates {
            let (pic, _) = self.trial(s, scene, base, i, &[0; 4])?;
            if crop(&pic, t.patch)? == expected {
                hits.push(i)
            }
        }
        let [i] = hits[..] else {
            return Err(format!(
                "{} of {} heads matched",
                hits.len(),
                candidates.len()
            ));
        };
        let mut copies = (root..=base.ram.len() - 4)
            .filter(|&j| {
                let p = ptr(j);
                i.abs_diff(j) >= 4
                    && p >= root
                    && p + 4 <= base.ram.len()
                    && base.ram[p..p + 4] == [0; 4]
            })
            .collect::<Vec<_>>();
        let common = |j: usize| {
            base.ram[i..i + 4]
                .iter()
                .zip(&base.ram[j..j + 4])
                .filter(|(a, b)| a == b)
                .count()
        };
        copies.sort_by_key(|&j| (4 - common(j), i.abs_diff(j)));
        for j in copies.into_iter().take(24) {
            if common(j) == 0 {
                continue;
            }
            let (pic, said) = self.trial(s, scene, base, j, &[0; 4])?;
            if pic.pixels != base.pic.pixels || said != base.said {
                continue;
            }
            let p = location(s, i).ok_or("no head")?;
            let control = location(s, j).ok_or("no pointer control")?;
            println!("verified {} {p} single to empty ({changed} pixels), {control} unchanged, {} matching bytes",t.name,common(j));
            return Ok((
                i,
                Evidence {
                    place: p.to_string(),
                    width: 4,
                    kind: "chain".into(),
                    scale: None,
                    labels: BTreeMap::new(),
                    before: "1".into(),
                    predicted: "0".into(),
                    patch: t.patch,
                    changed,
                    control: control.to_string(),
                    control_pixels: 0,
                    control_match: common(j),
                    moment: format!("names-{}-before", t.scene),
                    candidates: candidates.len(),
                    rejected: candidates.len() - 1,
                },
            ));
        }
        Err("no neutral pointer control".into())
    }

    fn selector(
        &self,
        s: &mut Session,
        t: &Test,
        scene: &Scene,
        base: &Stop,
        root: usize,
    ) -> Result<(usize, Evidence)> {
        let other = t
            .other
            .as_ref()
            .and_then(|id| self.stops.get(id))
            .ok_or("need a second view")?;
        if !base.said.contains(&t.value) || !other.said.contains(&t.new) {
            return Err("missing place in game text".into());
        }
        let expected = crop(&other.pic, t.patch)?;
        let pre = crop(&base.pic, t.patch)?;
        let changed = pre.iter().zip(&expected).filter(|(a, b)| a != b).count();
        if changed == 0 {
            return Err("same patch".into());
        }
        let at = |b: &Stop, i: usize| u16::from_le_bytes([b.ram[i], b.ram[i + 1]]) as usize;
        let positions = |word: &str| {
            matches_at(
                &base.ram,
                &[&[word.len() as u8][..], word.as_bytes()].concat(),
            )
        };
        let from = positions(&t.value);
        let to = positions(&t.new);
        let places = (root..base.ram.len() - 1)
            .filter(|&i| {
                let (a, b) = (at(base, i), at(other, i));
                a != b && from.iter().any(|&p| p >= a && to.contains(&(p - a + b)))
            })
            .collect::<Vec<_>>();
        println!("{} {} candidate selectors", t.name, places.len());
        if places.len() > 128 {
            return Err("ambiguous selector".into());
        }
        let mut hits = vec![];
        for &i in &places {
            let (pic, said) = self.trial(s, scene, base, i, &other.ram[i..i + 2])?;
            if crop(&pic, t.patch)? == expected && said.contains(&t.new) {
                hits.push(i)
            }
        }
        let [i] = hits[..] else {
            return Err(format!(
                "{} of {} selectors matched",
                hits.len(),
                places.len()
            ));
        };
        let mut copies = matches_at(&base.ram, &base.ram[i..i + 2]);
        copies.retain(|&j| j >= root && i.abs_diff(j) >= 2);
        copies.sort_by_key(|&j| i.abs_diff(j));
        for j in copies.into_iter().take(24) {
            let (pic, said) = self.trial(s, scene, base, j, &other.ram[i..i + 2])?;
            if pic.pixels != base.pic.pixels || said != base.said {
                continue;
            }
            let p = location(s, i).ok_or("no selector")?;
            let control = location(s, j).ok_or("no matching copy")?;
            let before = at(base, i).to_string();
            let predicted = at(other, i).to_string();
            let labels = BTreeMap::from([
                (before.clone(), t.value.clone()),
                (predicted.clone(), t.new.clone()),
            ]);
            println!(
                "verified {} {p} {before} -> {predicted} ({changed} pixels), {control} unchanged",
                t.name
            );
            return Ok((
                i,
                Evidence {
                    place: p.to_string(),
                    width: 2,
                    kind: "uint".to_owned(),
                    scale: None,
                    labels,
                    before,
                    predicted,
                    patch: t.patch,
                    changed,
                    control: control.to_string(),
                    control_pixels: 0,
                    control_match: 2,
                    moment: format!("names-{}-before", t.scene),
                    candidates: places.len(),
                    rejected: places.len() - 1,
                },
            ));
        }
        Err("no neutral selector control".into())
    }

    fn trial(
        &self,
        s: &mut Session,
        scene: &Scene,
        stop: &Stop,
        i: usize,
        bytes: &[u8],
    ) -> Result<(Picture, String)> {
        s.load(&stop.before)?;
        s.machine
            .ram()
            .get_mut(i..i + bytes.len())
            .ok_or("probe outside RAM")?
            .copy_from_slice(bytes);
        let said = draw(s, scene, self.keys, self.reader)?;
        Ok((s.dots(), said))
    }

    fn measure(&self, s: &mut Session, t: &Test) -> Result<(usize, Evidence)> {
        let scene = self
            .plan
            .scene
            .iter()
            .find(|v| v.id == t.scene)
            .ok_or("unknown scene")?;
        let base = &self.stops[&t.scene];
        s.load(&base.before)?;
        let root = s
            .parts()
            .loaded()
            .iter()
            .map(|p| p.base as usize)
            .min()
            .ok_or("no part loaded")?;
        if t.kind == "selector" {
            return self.selector(s, t, scene, base, root);
        }
        if t.kind == "chain" {
            return self.chain(s, t, scene, base, root);
        }
        let was = encode(t, &t.value)?;
        let new = encode(t, &t.new)?;
        if new.len() != was.len() || was == new || new.is_empty() {
            return Err("expected two different values of equal width".into());
        }
        let pre = crop(&base.pic, t.patch)?;
        let other = t.other.as_ref().and_then(|id| self.stops.get(id));
        let predicted = if let Some(field) = &t.reference {
            let source = *self.found.get(field).ok_or("reference field missing")?;
            let sample = t.sample.as_ref().ok_or("need expected text")?;
            let (pic, _) = self.trial(s, scene, base, source, sample.as_bytes())?;
            Some(crop(&pic, t.patch)?)
        } else if let Some([x, y]) = t.donor {
            Some(crop(&base.pic, [x, y, t.patch[2], t.patch[3]])?)
        } else if let Some(after) = other {
            Some(crop(&after.pic, t.patch)?)
        } else {
            None
        };
        if predicted.as_ref() == Some(&pre) {
            return Err("reference glyphs equal".into());
        }
        if predicted.is_none() && !base.said.contains(&format!("{}{}", t.prefix, t.value)) {
            return Err(format!("{} not printed", t.value));
        }
        let mut places = matches_at(&base.ram, &was)
            .into_iter()
            .filter(|&i| i >= root)
            .collect::<Vec<_>>();
        let all = places.clone();
        if let Some(after) = other {
            places.retain(|&i| after.ram[i..i + new.len()] == new)
        }
        if let Some(anchor) = &t.near {
            let anchor = *self
                .found
                .get(anchor)
                .ok_or_else(|| format!("no anchor {anchor}"))?;
            let limit = t.within.ok_or("need search extent")?;
            places.retain(|&i| i >= anchor && i - anchor < limit);
        }
        if places.len() > 128 {
            return Err(format!("{} ambiguous candidate locations", places.len()));
        }
        println!("{} {} candidates", t.name, places.len());
        let mut hits = vec![];
        for &i in &places {
            let (pic, said) = self.trial(s, scene, base, i, &new)?;
            let actual = crop(&pic, t.patch)?;
            let changed = pre.iter().zip(&actual).filter(|(a, b)| a != b).count();
            if changed != 0
                && predicted.as_ref().map_or_else(
                    || said.contains(&format!("{}{}", t.prefix, t.new)),
                    |expected| expected == &actual,
                )
            {
                hits.push((i, changed));
            }
        }
        let [(i, changed)] = hits[..] else {
            return Err(format!(
                "{} of {} candidates matched",
                hits.len(),
                places.len()
            ));
        };
        let mut similar = all
            .into_iter()
            .filter(|&j| j != i)
            .map(|j| (j, was.len(), new.clone()))
            .collect::<Vec<_>>();
        if t.kind != "uint" {
            let diff = was.iter().zip(&new).position(|(a, b)| a != b).unwrap();
            let mut candidates = matches_at(&base.ram, &[was[diff]]);
            candidates.retain(|&j| {
                j >= root
                    && j != i + diff
                    && j > 0
                    && j + 1 < base.ram.len()
                    && (base.ram[j - 1].is_ascii_alphabetic()
                        || base.ram[j + 1].is_ascii_alphabetic())
            });
            candidates.sort_by_key(|&j| j.abs_diff(i));
            similar.extend(
                candidates
                    .into_iter()
                    .take(24)
                    .map(|j| (j, 1, vec![new[diff]])),
            );
        } else {
            similar.sort_by_key(|(j, _, _)| j.abs_diff(i));
        }
        for (j, len, ctrl) in similar.into_iter().take(24) {
            if j < i + was.len() && j + len > i {
                continue;
            }
            let Some(control) = location(s, j) else {
                continue;
            };
            let (pic, said) = self.trial(s, scene, base, j, &ctrl)?;
            if pic.pixels != base.pic.pixels || said != base.said {
                continue;
            }
            let p = location(s, i).ok_or("outside program")?;
            println!(
                "verified {} {p} {} -> {} ({changed} pixels), {control} unchanged",
                t.name, t.value, t.new
            );
            return Ok((
                i,
                Evidence {
                    place: p.to_string(),
                    width: if t.width > 0 { t.width } else { was.len() },
                    kind: t.kind.clone(),
                    scale: t.scale,
                    labels: t.labels.clone(),
                    before: t.value.clone(),
                    predicted: t.new.clone(),
                    patch: t.patch,
                    changed,
                    control: control.to_string(),
                    control_pixels: 0,
                    control_match: len,
                    moment: format!("names-{}-before", t.scene),
                    candidates: places.len(),
                    rejected: places.len() - 1,
                },
            ));
        }
        Err("no neutral control".into())
    }
}

pub fn run(game: &Game, values: &Table, mut schema: Table) -> Result<()> {
    let plan: Plan = section(values, "readout")?
        .clone()
        .try_into()
        .map_err(|e| format!("readout: {e}"))?;
    let keys = if plan.script.is_empty() {
        String::new()
    } else {
        std::fs::read_to_string(game.path(&plan.script)).map_err(|e| e.to_string())?
    };
    let mut s = game.start_with(&bare())?;
    s.run_up(60_000)?;
    let letters = schema
        .get("letters")
        .and_then(Value::as_str)
        .map(str::parse)
        .transpose()?;
    let stops = collect(game, &mut s, &plan, &keys, letters.as_ref())?;
    let mut runner = Run {
        plan: &plan,
        keys: &keys,
        reader: letters.as_ref(),
        stops: &stops,
        found: BTreeMap::new(),
    };
    let mut rejected = Vec::new();
    let fields = schema
        .entry("fields")
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .ok_or("fields")?;
    for t in &plan.test {
        match runner.measure(&mut s, t) {
            Ok((i, proof)) => {
                if !t.linked.is_empty() {
                    let ptr = &stops[&t.scene].ram[i..i + 4];
                    let base = session::linear(
                        u16::from_le_bytes([ptr[2], ptr[3]]),
                        u16::from_le_bytes([ptr[0], ptr[1]]),
                    );
                    for field in &t.linked {
                        let target = runner.found.get(field).ok_or("unproved linked field")?;
                        let offset = target.checked_sub(base).ok_or("invalid member field")?;
                        let f = fields
                            .get_mut(field)
                            .and_then(Value::as_table_mut)
                            .ok_or("missing linked field")?;
                        let old = f
                            .insert("place".into(), proof.place.clone().into())
                            .ok_or("missing target")?;
                        f.insert("target".into(), old);
                        f.insert("offset".into(), (offset as i64).into());
                    }
                }
                runner.found.insert(t.name.clone(), i);
                let mut measured = Value::try_from(proof).map_err(|e| e.to_string())?;
                if t.kind == "selector" {
                    let stop = &stops[&t.scene];
                    let other = &stops[t.other.as_ref().ok_or("no comparison")?];
                    let offset = |r: &Stop| u16::from_le_bytes([r.ram[i], r.ram[i + 1]]) as usize;
                    let pattern = |word: &str| [&[word.len() as u8][..], word.as_bytes()].concat();
                    let positions = matches_at(&stop.ram, &pattern(&t.value))
                        .into_iter()
                        .filter_map(|p| p.checked_sub(offset(stop)))
                        .filter(|&start| {
                            stop.ram
                                .get(start + offset(other)..)
                                .is_some_and(|r| r.starts_with(&pattern(&t.new)))
                        })
                        .collect::<Vec<_>>();
                    if let [start] = positions[..] {
                        measured.as_table_mut().ok_or("not a field")?.insert(
                            "table".into(),
                            location(&s, start)
                                .ok_or("no label table")?
                                .to_string()
                                .into(),
                        );
                    }
                }
                fields.insert(t.name.clone(), measured);
            }
            Err(e) => {
                println!("REJECT {}: {e}", t.name);
                rejected.push(t.name.clone())
            }
        }
    }
    let mut display = Table::new();
    display.insert("description".into(), plan.description.clone().into());
    display.insert("panel".into(), plan.panel.clone().into());
    schema.insert("display".into(), Value::Table(display));
    for group in &plan.group {
        let mut positions = group
            .fields
            .iter()
            .filter_map(|k| runner.found.get(k))
            .copied()
            .collect::<Vec<_>>();
        positions.sort_unstable();
        let Some(&first) = positions.first() else {
            continue;
        };
        let apart = positions
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .min()
            .unwrap_or(0);
        let mut entry = Table::new();
        entry.insert(
            "first".into(),
            location(&s, first).ok_or("no base")?.to_string().into(),
        );
        entry.insert("apart".into(), (apart as i64).into());
        entry.insert("count".into(), (positions.len() as i64).into());
        if apart > 0 {
            let indices = positions
                .iter()
                .map(|p| (p - first) / apart)
                .collect::<Vec<_>>();
            entry.insert(
                "indices".into(),
                Value::try_from(indices).map_err(|e| e.to_string())?,
            );
        }
        let mut members = group
            .fields
            .iter()
            .filter(|k| runner.found.contains_key(*k))
            .collect::<Vec<_>>();
        members.sort_by_key(|key| runner.found[*key]);
        entry.insert(
            "fields".into(),
            Value::try_from(members).map_err(|e| e.to_string())?,
        );
        schema.insert(group.name.clone(), Value::Table(entry));
    }
    put(game, "names.toml", &schema)?;
    if rejected.is_empty() {
        Ok(())
    } else {
        Err(format!("unproven fields: {rejected:?}"))
    }
}
