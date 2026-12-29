use serde::{Deserialize, Serialize};
use session::Picture;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FOLDER: &str = "Scenarios";
const CARD: &str = "scenario.toml";
const START: &str = "start.moment";
const ANSWER: &str = "answer.toml";
const FLAWS: &str = "errors.txt";
const MOST: usize = 8;
const AGAIN: Duration = Duration::from_millis(20);
const TIMES: usize = 25;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Card {
    pub title: String,
    pub now: String,
    pub keys: Vec<String>,
    pub question: String,
    pub answers: Vec<String>,
    pub switches: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Answer {
    pub answer: String,
    pub said: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    folder: PathBuf,
    pub(crate) card: Card,
    pub(crate) answer: Answer,
    pub(crate) is_lost: bool,
}

fn kept(file: &Path, text: &str) -> Result<(), String> {
    let mut done = game::write(file, text.as_bytes());
    for _ in 0..TIMES {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(AGAIN);
        done = game::write(file, text.as_bytes());
    }
    done
}

impl Scenario {
    fn read(folder: PathBuf, shown: &[&str]) -> Result<Self, String> {
        let text = std::fs::read_to_string(folder.join(CARD)).map_err(|why| why.to_string())?;
        let mut card: Card = toml::from_str(&text).map_err(|why| why.message().to_string())?;
        if card.title.is_empty() || !folder.join(START).is_file() {
            return Err(format!("it needs a title and {START}"));
        }
        if card.keys.len() > MOST || card.keys.iter().any(|line| !line.contains(" : ")) {
            return Err(format!("keys needs at most {MOST} lines, each \"key : what happens\""));
        }
        if let Some(name) = card.switches.keys().find(|name| !shown.contains(&name.as_str())) {
            return Err(format!("the tab Changes has no \"{name}\""));
        }
        if card.answers.is_empty() {
            card.answers = ["Yes", "No"].map(str::to_string).to_vec();
        }
        let answer = std::fs::read_to_string(folder.join(ANSWER)).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default();
        Ok(Self { folder, card, answer, is_lost: false })
    }

    pub(crate) fn all(player: &Path, shown: &[&str]) -> (Vec<Self>, Vec<String>) {
        let entries = std::fs::read_dir(player.with_file_name(FOLDER)).into_iter().flatten().flatten();
        let mut folders: Vec<_> = entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
        folders.sort();
        let (mut all, mut flaws) = (Vec::new(), Vec::new());
        for folder in folders {
            let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match Self::read(folder, shown) {
                Ok(scenario) => all.push(scenario),
                Err(why) => flaws.push(format!("{name} cannot be shown: {why}")),
            }
        }
        (all, flaws)
    }

    pub(crate) fn complain(player: &Path, flaws: &[String]) {
        let file = player.with_file_name(FOLDER).join(FLAWS);
        let done = if flaws.is_empty() { std::fs::remove_file(&file).map_err(|why| why.to_string()) } else { game::write(&file, flaws.join("\n").as_bytes()) };
        if let Err(why) = done.or_else(|why| if file.exists() { Err(why) } else { Ok(()) }) {
            eprintln!("{}: {why}", file.display());
        }
    }

    pub fn title(&self) -> &str {
        &self.card.title
    }

    pub fn lay(&self, player: &Path, names: &BTreeMap<String, String>) -> Result<PathBuf, String> {
        let own = self.folder.join("Player");
        if own.exists() {
            std::fs::remove_dir_all(&own).map_err(|why| format!("{}: {why}", own.display()))?;
        }
        game::write(&own.join("continue.moment"), &game::read(&self.folder.join(START))?)?;
        let text = std::fs::read_to_string(player.join("settings.toml")).unwrap_or_default();
        let mut settings: toml::Table = text.parse().map_err(|why: toml::de::Error| why.to_string())?;
        settings.entry("fullscreen").or_insert(false.into());
        let changes = settings.entry("changes").or_insert(toml::Table::new().into());
        for (shown, on) in &self.card.switches {
            let name = names.iter().find(|(_, called)| *called == shown).map_or(shown, |(name, _)| name);
            changes.as_table_mut().ok_or("settings.toml: changes is no table")?.insert(name.clone(), (*on).into());
        }
        game::write(&own.join("settings.toml"), settings.to_string().as_bytes())?;
        Ok(own)
    }

    pub(crate) fn told(&mut self, answer: Answer, picture: Option<Picture>) {
        let name = if answer.said.len() > self.answer.said.len() { format!("said-{}.png", answer.said.len()) } else { "answer.png".into() };
        let done = toml::to_string(&answer).map_err(|why| why.to_string()).and_then(|text| kept(&self.folder.join(ANSWER), &text));
        self.is_lost = done.is_err();
        match done {
            Ok(()) => self.answer = answer,
            Err(why) => eprintln!("the answer to {} is not kept: {why}", self.card.title),
        }
        if let Some(Err(why)) = picture.map(|picture| game::keep_picture(&self.folder.join(name), &picture)) {
            eprintln!("the answer to {} has no picture: {why}", self.card.title);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_has_a_folder_of_its_own() {
        let root = std::env::temp_dir().join(format!("plus-scenario-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (player, folder) = (root.join("Player"), root.join("Scenarios/01-hall"));
        let put = |path: PathBuf, text: &str| game::write(&path, text.as_bytes()).unwrap();
        let all = || Scenario::all(&player, &["Pause", "High-resolution graphics"]);
        assert_eq!(all(), (vec![], vec![]));
        put(player.join("settings.toml"), "fullscreen = true\n[changes]\nPause = true\nSharp = true\n");
        put(player.join("continue.moment"), "his");
        put(folder.join(CARD), "title = \"The hall\"\nkeys = [\"SPACE : go on\"]\nswitches = { \"High-resolution graphics\" = false }\n");
        put(root.join("Scenarios/02-broken/scenario.toml"), "titel = 1");
        assert_eq!(all().1.len(), 2);
        put(folder.join(START), "ours");
        assert!(Scenario::all(&player, &["Pause", "Sharp"]).1[0].contains("High-resolution graphics"));
        let (mut found, flaws) = all();
        assert!(found.len() == 1 && flaws.len() == 1 && found[0].card.answers == ["Yes", "No"]);
        let names = BTreeMap::from([("Sharp".to_string(), "High-resolution graphics".to_string())]);
        for _ in 0..2 {
            let own = found[0].lay(&player, &names).unwrap();
            assert_eq!(std::fs::read_to_string(own.join("continue.moment")).unwrap(), "ours");
            let settings: toml::Table = std::fs::read_to_string(own.join("settings.toml")).unwrap().parse().unwrap();
            assert!(settings["changes"]["Pause"] == true.into() && settings["changes"]["Sharp"] == false.into() && settings["fullscreen"] == true.into());
            put(own.join("place-1.moment"), "made in the try-out");
        }
        assert_eq!(std::fs::read_to_string(player.join("continue.moment")).unwrap(), "his");
        let dot = || Some(Picture { width: 1, height: 1, pixels: vec![0] });
        found[0].told(Answer { answer: "Yes".into(), said: Vec::new() }, dot());
        found[0].told(Answer { answer: "Yes".into(), said: vec!["It is \"good\".".into()] }, dot());
        assert!(folder.join("answer.png").is_file() && folder.join("said-1.png").is_file());
        assert!(all().0 == found && !found[0].is_lost);
        std::fs::remove_file(folder.join(ANSWER)).unwrap();
        std::fs::create_dir(folder.join(ANSWER)).unwrap();
        found[0].told(Answer { answer: "No".into(), said: Vec::new() }, None);
        assert!(found[0].is_lost && found[0].answer.answer == "Yes");
        std::fs::remove_dir(folder.join(ANSWER)).unwrap();
        found[0].told(Answer { answer: "No".into(), said: Vec::new() }, None);
        assert!(!found[0].is_lost && found[0].answer.answer == "No");
        let errors = root.join("Scenarios/errors.txt");
        for (flaws, is_there) in [(flaws, true), (vec![], false), (vec![], false)] {
            Scenario::complain(&player, &flaws);
            assert_eq!(errors.is_file(), is_there);
        }
        assert_eq!(all().0.len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
