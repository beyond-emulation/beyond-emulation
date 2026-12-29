use crate::change::{names, Change};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const LIST: &str = "changes.toml";
const BEFORE: &str = "off.toml";
const CHOSEN: &str = "chosen.toml";
const LAYER: &str = "layer.toml";
const TRIAL: &str = "mine/trial";
const SHORT: usize = 60;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    #[default]
    On,
    Within,
    Off,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct Part {
    pub file: String,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct One {
    pub asked: String,
    pub when: String,
    pub from: String,
    pub state: State,
    #[serde(rename = "part")]
    pub parts: Vec<Part>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct List {
    change: Vec<One>,
}

impl One {
    pub fn short(&self) -> String {
        let mut short = String::new();
        for word in self.asked.split(|c: char| c.is_whitespace() || "=[]>()".contains(c)).filter(|word| !word.is_empty()) {
            if short.len() + word.len() > SHORT {
                return short + " ...";
            }
            short += if short.is_empty() { "" } else { " " };
            short += word;
        }
        short
    }
}

pub(crate) type Texts = BTreeMap<String, String>;
type Lists = BTreeMap<String, Vec<String>>;

pub(crate) fn folder(player: &Path) -> PathBuf {
    player.join("mine")
}

pub(crate) fn list(player: &Path) -> Vec<One> {
    let text = std::fs::read_to_string(folder(player).join(LIST)).unwrap_or_default();
    toml::from_str::<List>(&text).map_err(|why| eprintln!("his changes cannot be read: {why}")).unwrap_or_default().change
}

fn keep(path: &Path, list: &[One]) -> Result<(), String> {
    let text = toml::to_string(&List { change: list.to_vec() }).map_err(|why| why.to_string())?;
    game::write(path, text.as_bytes())
}

pub(crate) fn texts(folder: &Path) -> Texts {
    names(folder).into_iter().filter_map(|name| Some((name.clone(), std::fs::read_to_string(folder.join(name)).ok()?))).collect()
}

fn put(folder: &Path, texts: &Texts) -> Result<(), String> {
    texts.iter().try_for_each(|(name, text)| game::write(&folder.join(name), text.as_bytes()))
}

fn over(list: &mut [One], texts: &mut Texts) {
    for one in list {
        let mut next = texts.clone();
        let mut is_within = true;
        let fits = one.parts.iter().all(|part| {
            let Some(text) = next.get_mut(&part.file) else { return false };
            let (is_there, many) = (!part.new.is_empty() && text.contains(&part.new), text.matches(&part.old).count());
            if is_there && (many != 1 || part.new.contains(&part.old)) {
                return true;
            }
            if many == 1 {
                *text = text.replacen(&part.old, &part.new, 1);
                is_within = false;
            }
            many == 1
        });
        one.state = if !fits { State::Off } else if is_within { State::Within } else { State::On };
        if one.state == State::On {
            *texts = next;
        }
    }
}

fn lists(texts: &Texts) -> Lists {
    let layer: toml::Table = texts.get(LAYER).and_then(|text| text.parse().ok()).unwrap_or_default();
    let one = |change: &toml::Value| {
        let all = ["choices", "rates"].iter().find_map(|key| change.get(key)?.as_array())?;
        Some((change.get("name")?.as_str()?.to_string(), all.iter().map(toml::Value::to_string).collect()))
    };
    layer.get("change").and_then(toml::Value::as_array).into_iter().flatten().filter_map(one).collect()
}

pub(crate) fn follow(player: &Path, from: &Texts, to: &Texts) -> Result<(), String> {
    let (path, known_path) = (player.join("settings.toml"), folder(player).join(CHOSEN));
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let mut settings: toml::Table = text.parse().map_err(|why: toml::de::Error| format!("settings.toml: {}", why.message()))?;
    let Some(chosen) = settings.get_mut("choices").and_then(toml::Value::as_table_mut) else { return Ok(()) };
    let mut known: BTreeMap<String, String> = toml::from_str(&std::fs::read_to_string(&known_path).unwrap_or_default()).unwrap_or_default();
    let (base, from) = (lists(&texts(&folder(player).join("base"))), lists(from));
    let mut is_new = false;
    for (name, new) in lists(to) {
        let Some(old) = from.get(&name).filter(|old| **old != new) else { continue };
        let Some(label) = chosen.get(&name).and_then(toml::Value::as_integer).and_then(|at| old.get(at as usize)) else { continue };
        if base.get(&name).unwrap_or(old).contains(label) {
            known.insert(name.clone(), label.clone());
        }
        let at = [Some(label), known.get(&name)].into_iter().flatten().find_map(|label| new.iter().position(|one| one == label));
        if let Some(at) = at {
            chosen.insert(name, (at as i64).into());
        } else {
            chosen.remove(&name);
        }
        is_new = true;
    }
    if !is_new {
        return Ok(());
    }
    game::write(&known_path, toml::to_string(&known).map_err(|why| why.to_string())?.as_bytes())?;
    game::write(&path, settings.to_string().as_bytes())
}

pub(crate) fn joins(player: &Path, own: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(own.join("parts.toml")) else { return Ok(()) };
    let mut one: One = toml::from_str(&text).map_err(|why| format!("parts.toml: {why}"))?;
    one.from = own.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    let mut all = list(player);
    keep(&own.join(BEFORE), &all)?;
    all.push(one);
    keep(&own.join("list.toml"), &all)?;
    let known = names(&folder(player).join("base"));
    let first = texts(&own.join("before")).into_iter().filter(|(name, _)| !known.contains(name)).collect();
    put(&own.join("base"), &first)
}

fn trial(player: &Path, list: &[One], new: &Texts) -> Result<Change, String> {
    let own = player.join(TRIAL);
    if own.exists() {
        std::fs::remove_dir_all(&own).map_err(|why| format!("{}: {why}", own.display()))?;
    }
    keep(&own.join("list.toml"), list)?;
    put(&own.join("new"), new)?;
    Ok(Change::at(player, TRIAL))
}

pub(crate) fn without(player: &Path, which: usize) -> Result<Change, String> {
    let (mut all, mine) = (list(player), folder(player));
    if which < all.len() {
        all.remove(which);
    }
    let mut new = texts(&mine.join("base"));
    over(&mut all, &mut new);
    let change = trial(player, &all, &new)?;
    keep(&player.join(TRIAL).join(BEFORE), &list(player))?;
    Ok(change)
}

pub(crate) fn forget(player: &Path, which: usize) -> Result<(), String> {
    let mut all = list(player);
    if which < all.len() {
        all.remove(which);
    }
    keep(&folder(player).join(LIST), &all)
}

pub(crate) fn after_install(player: &Path, game: &Path) -> Result<Option<Change>, String> {
    let (mut all, mine) = (list(player), folder(player));
    let (now, mut base) = (texts(&mine.join("now")), texts(&mine.join("base")));
    let installed: Texts = now.keys().filter_map(|name| Some((name.clone(), std::fs::read_to_string(game.join(name)).ok()?))).collect();
    if all.is_empty() || installed == now {
        return Ok(None);
    }
    base.retain(|name, _| installed.contains_key(name));
    for name in now.keys().filter(|name| !installed.contains_key(*name)) {
        ["now", "base"].iter().for_each(|own| drop(std::fs::remove_file(mine.join(own).join(name))));
    }
    base.extend(installed.iter().filter(|(name, text)| now.get(*name) != Some(text)).map(|(name, text)| (name.clone(), text.clone())));
    let mut new = base.clone();
    over(&mut all, &mut new);
    let change = trial(player, &all, &new)?;
    let own = player.join(TRIAL);
    put(&own.join("base"), &base)?;
    all.iter_mut().filter(|one| one.state == State::On).for_each(|one| one.state = State::Off);
    keep(&own.join(BEFORE), &all)?;
    change.lay(game)?;
    Ok(Some(change))
}

pub(crate) fn settle(player: &Path, own: &Path, is_taken: bool) -> Result<(), String> {
    let (mine, list) = (folder(player), own.join(if is_taken { "list.toml" } else { BEFORE }));
    if !list.is_file() {
        return Ok(());
    }
    put(&mine.join("base"), &texts(&own.join("base")))?;
    put(&mine.join("now"), &texts(&own.join(if is_taken { "new" } else { "before" })))?;
    game::write(&mine.join(LIST), &game::read(&list)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bed {
        root: PathBuf,
        game: PathBuf,
        player: PathBuf,
    }

    impl Bed {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("plus-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            Self { game: root.join("games/flames"), player: root.join("Player"), root }
        }

        fn install(&self, text: &str) {
            game::write(&self.game.join(LAYER), text.as_bytes()).unwrap();
        }

        fn is_now(&self, text: &str) {
            assert_eq!(std::fs::read_to_string(self.game.join(LAYER)).unwrap(), text);
        }

        fn ask(&self, number: usize, asked: &str, old: &str, new: &str) -> Change {
            let own = self.player.join(format!("ask/{number:04}/try-1"));
            let text = std::fs::read_to_string(self.game.join(LAYER)).unwrap();
            game::write(&own.join("new").join(LAYER), text.replacen(old, new, 1).as_bytes()).unwrap();
            let one = One { asked: asked.into(), parts: vec![Part { file: LAYER.into(), old: old.into(), new: new.into() }], ..One::default() };
            game::write(&own.join("parts.toml"), toml::to_string(&one).unwrap().as_bytes()).unwrap();
            let change = Change::of(&self.player.join(format!("ask/{number:04}"))).unwrap();
            change.lay(&self.game).unwrap();
            change.taken();
            change
        }

        fn start(&self) -> bool {
            Change::undo(&self.game, &self.player);
            let change = after_install(&self.player, &self.game).unwrap();
            change.iter().for_each(Change::taken);
            change.is_some()
        }

        fn states(&self) -> Vec<State> {
            list(&self.player).iter().map(|one| one.state).collect()
        }

        fn puts_back(&self, which: usize) {
            let change = without(&self.player, which).unwrap();
            change.lay(&self.game).unwrap();
            change.taken();
        }
    }

    impl Drop for Bed {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn his_changes_outlive_an_install() {
        let bed = Bed::new("mine");
        bed.install("speed = 1\nsign = a\n");
        bed.ask(1, "Faster", "speed = 1", "speed = 2");
        bed.ask(2, "Another sign", "sign = a", "sign = b\nbig = yes");
        bed.ask(3, "Even bigger", "big = yes", "big = very");
        bed.is_now("speed = 2\nsign = b\nbig = very\n");
        assert!(!bed.start() && list(&bed.player)[1].from == "0002");
        bed.install("speed = 1\nsign = a\n");
        assert!(bed.start());
        bed.is_now("speed = 2\nsign = b\nbig = very\n");
        bed.install("new = 1\nspeed = 2\nsign = a\n");
        assert!(bed.start() && bed.states() == [State::Within, State::On, State::On]);
        bed.is_now("new = 1\nspeed = 2\nsign = b\nbig = very\n");
        bed.puts_back(1);
        bed.is_now("new = 1\nspeed = 2\nsign = a\n");
        assert!(!bed.start() && bed.states() == [State::Within, State::Off]);
        bed.install("speed = 1\nsign = c\n");
        assert!(bed.start() && bed.states() == [State::On, State::Off]);
        bed.install("speed = 1 # new\n");
        let change = after_install(&bed.player, &bed.game).unwrap().unwrap();
        bed.is_now("speed = 2 # new\n");
        change.back(&bed.game, "it does not start");
        bed.is_now("speed = 1 # new\n");
        assert!(!bed.start() && bed.states() == [State::Off, State::Off]);
        forget(&bed.player, 0).unwrap();
        assert!(list(&bed.player).len() == 1 && list(&bed.player)[0].short() == "Even bigger");
    }

    #[test]
    fn what_fails_later_is_gone_for_good() {
        let bed = Bed::new("later");
        bed.install("speed = 1\nsign = a\n");
        bed.ask(1, "Faster", "speed = 1", "speed = 2");
        let bad = bed.ask(2, "Another sign", "sign = a", "sign = b");
        bad.back(&bed.game, "it stopped after an hour");
        bed.is_now("speed = 2\nsign = a\n");
        assert!(!bed.start() && bed.states() == [State::On]);
        let back = without(&bed.player, 0).unwrap();
        back.lay(&bed.game).unwrap();
        back.taken();
        back.back(&bed.game, "it stopped after an hour");
        bed.is_now("speed = 2\nsign = a\n");
        assert!(!bed.start() && bed.states() == [State::On]);
        without(&bed.player, 0).unwrap().lay(&bed.game).unwrap();
        bed.install("speed = 1\nsign = c\n");
        assert!(bed.start());
        bed.is_now("speed = 2\nsign = c\n");
        std::fs::remove_file(bed.game.join(LAYER)).unwrap();
        assert!(bed.start() && bed.states() == [State::Off] && !bed.start());
    }

    #[test]
    fn a_choice_follows_its_name() {
        let bed = Bed::new("choice");
        let layer = |all: &str| format!("[[change]]\nname = \"Aim\"\nchoices = [{all}]\n\n[[change]]\nname = \"Pace\"\nrates = [1.0, 2.5]\n");
        let chooses = |which: usize| game::write(&bed.player.join("settings.toml"), format!("fullscreen = true\n[changes]\nAim = true\n[choices]\nAim = {which}\nPace = 1\n").as_bytes()).unwrap();
        let is_chosen = |which: Option<i64>| {
            let settings: toml::Table = std::fs::read_to_string(bed.player.join("settings.toml")).unwrap().parse().unwrap();
            assert_eq!(settings["choices"].get("Aim").and_then(toml::Value::as_integer), which);
            assert!(settings["fullscreen"] == true.into() && settings["changes"]["Aim"] == true.into() && settings["choices"]["Pace"] == 1.into());
        };
        bed.install(&layer("\"Slow\", \"Fast\""));
        chooses(0);
        bed.ask(1, "Slower still", "\"Fast\"]", "\"Fast\", \"Slower\"]");
        is_chosen(Some(0));
        chooses(2);
        bed.ask(2, "One in front", "[\"Slow\"", "[\"First\", \"Slow\"");
        is_chosen(Some(3));
        bed.puts_back(0);
        is_chosen(Some(1));
        bed.puts_back(0);
        is_chosen(Some(0));
        bed.is_now(&layer("\"Slow\", \"Fast\""));
        let bad = bed.ask(3, "Slower still", "\"Fast\"]", "\"Fast\", \"Slower\"]");
        chooses(2);
        bad.back(&bed.game, "it stopped");
        is_chosen(Some(0));
        bed.ask(4, "Slower still", "\"Fast\"]", "\"Fast\", \"Slower\"]");
        chooses(2);
        bed.install(&layer("\"Slow\", \"Middle\", \"Fast\""));
        assert!(bed.start() && bed.states() == [State::On]);
        is_chosen(Some(3));
        bed.install(&layer("\"Creeping\", \"Slow\""));
        assert!(bed.start() && bed.states() == [State::Off]);
        is_chosen(Some(1));
    }
}
