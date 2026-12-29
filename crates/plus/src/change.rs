use crate::mine;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TRYING: &str = "mine/trying";
const DONE: &str = "done";
const FAILED: &str = "failed.txt";
const ENDED: &str = "the program ended while this change was tried";
const EARLY: Duration = Duration::from_secs(180);

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    player: PathBuf,
    folder: PathBuf,
}

pub(crate) fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|entry| entry.path().is_file()).filter_map(|entry| entry.file_name().into_string().ok()).collect()
}

fn told(done: Result<(), String>) {
    if let Err(why) = done {
        eprintln!("a change of the game: {why}");
    }
}

impl Change {
    fn last(question: &Path) -> Option<PathBuf> {
        (1..10).rev().map(|number| question.join(format!("try-{number}"))).find(|folder| folder.is_dir())
    }

    pub(crate) fn was_taken_back(question: &Path) -> bool {
        Self::last(question).is_some_and(|folder| folder.join("before").is_dir() && folder.join(FAILED).exists() && !folder.join("answer.md").exists())
    }

    pub(crate) fn of(question: &Path) -> Option<Self> {
        let folder = Self::last(question)?;
        let is_open = folder.join("new").is_dir() && !folder.join(DONE).exists() && !folder.join(FAILED).exists();
        is_open.then(|| Self { player: question.ancestors().nth(2).unwrap_or(question).to_path_buf(), folder })
    }

    pub(crate) fn at(player: &Path, own: &str) -> Self {
        Self { player: player.to_path_buf(), folder: player.join(own) }
    }

    pub(crate) fn on_trial(player: &Path) -> Option<Self> {
        let own = std::fs::read_to_string(player.join(TRYING)).ok()?;
        Some(Self::at(player, own.trim())).filter(|change| change.folder.is_dir())
    }

    fn mark(&self) -> PathBuf {
        self.player.join(TRYING)
    }

    fn copy(&self, from: &Path, to: &Path) -> Result<(), String> {
        names(&self.folder.join("new")).iter().try_for_each(|name| game::write(&to.join(name), &game::read(&from.join(name))?))
    }

    fn put_back(&self, game: &Path) -> Result<(), String> {
        let (new, before) = (mine::texts(&self.folder.join("new")), mine::texts(&self.folder.join("before")));
        let is_ours = |name: &str| std::fs::read_to_string(game.join(name)).ok().as_deref() == new.get(name).map(String::as_str);
        before.iter().filter(|(name, _)| is_ours(name)).try_for_each(|(name, text)| game::write(&game.join(name), text.as_bytes()))?;
        mine::settle(&self.player, &self.folder, false)?;
        mine::follow(&self.player, &new, &before)
    }

    pub fn lay(&self, game: &Path) -> Result<(), String> {
        let own = self.folder.strip_prefix(&self.player).unwrap_or(&self.folder);
        self.copy(game, &self.folder.join("before"))?;
        mine::joins(&self.player, &self.folder)?;
        game::write(&self.mark(), own.to_string_lossy().as_bytes())?;
        let mut ran = mine::texts(&self.folder.join("before"));
        ran.extend(mine::texts(&mine::folder(&self.player).join("now")));
        self.copy(&self.folder.join("new"), game)?;
        mine::follow(&self.player, &ran, &mine::texts(&self.folder.join("new")))
    }

    pub fn taken(&self) {
        if self.why().is_none() {
            told(mine::settle(&self.player, &self.folder, true).and_then(|()| game::write(&self.folder.join(DONE), b"")));
        }
        let _ = std::fs::remove_file(self.mark());
    }

    pub fn back(&self, game: &Path, why: &str) {
        println!("a change of the game is taken back: {why}");
        let before = self.folder.join("before");
        let is_early = std::fs::metadata(&before).and_then(|kept| kept.modified()).is_ok_and(|at| at.elapsed().unwrap_or_default() < EARLY);
        if before.is_dir() {
            told(self.put_back(game));
        }
        let _ = std::fs::remove_file(self.folder.join(DONE));
        told(game::write(&self.folder.join(FAILED), why.as_bytes()));
        if let Some(question) = self.folder.parent().filter(|_| is_early && why != ENDED) {
            let _ = std::fs::remove_file(question.join("writing.md"));
            let _ = std::fs::rename(question.join("answer.md"), self.folder.join("answer.md"));
        }
        let _ = std::fs::remove_file(self.mark());
    }

    pub(crate) fn undo(game: &Path, player: &Path) {
        if let Some(change) = Self::on_trial(player) {
            change.back(game, ENDED);
        }
    }

    pub fn at_start(game: &Path, player: &Path) -> Option<Self> {
        Self::undo(game, player);
        mine::after_install(player, game).unwrap_or_else(|why| {
            eprintln!("his changes are not in the game: {why}");
            None
        })
    }

    pub(crate) fn why(&self) -> Option<String> {
        std::fs::read_to_string(self.folder.join(FAILED)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_there_comes_back() {
        let root = std::env::temp_dir().join(format!("plus-change-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (game, question) = (root.join("game"), root.join("Player/ask/0007"));
        let put = |path: PathBuf, text: &str| game::write(&path, text.as_bytes()).unwrap();
        let is_now = |text: &str| std::fs::read_to_string(game.join("layer.toml")).unwrap() == text;
        let open = |number: usize, text: &str| {
            put(question.join(format!("try-{number}/new/layer.toml")), text);
            put(question.join("answer.md"), "It is bigger now.");
            Change::of(&question).unwrap()
        };
        put(game.join("layer.toml"), "old");
        assert!(Change::of(&question).is_none());
        let first = open(1, "broken");
        first.lay(&game).unwrap();
        assert!(is_now("broken"));
        first.back(&game, "it does not start");
        assert!(is_now("old") && Change::of(&question).is_none() && first.why().is_some());
        assert!(!question.join("answer.md").exists() && question.join("try-1/answer.md").exists() && !Change::was_taken_back(&question));
        let second = open(2, "new");
        second.lay(&game).unwrap();
        second.taken();
        Change::undo(&game, &root.join("Player"));
        assert!(is_now("new") && Change::of(&question).is_none() && question.join("try-2/done").exists());
        let third = open(3, "ends it");
        third.lay(&game).unwrap();
        Change::undo(&game, &root.join("Player"));
        assert!(is_now("new") && third.why().is_some() && question.join("answer.md").exists() && Change::was_taken_back(&question));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
