use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const FOUND: &str = "answerer.txt";
const NOBODY: &str = "Questions are answered by a Claude session on this PC. None is linked to the game now.";
const CALLING: &str = "Claude is being called to answer your questions. It takes a few seconds.";
const SILENT: &str = "it was called, but does not answer";
const NO_WINDOW: u32 = 0x0800_0000;
const PATIENCE: Duration = Duration::from_millis(2500);
const COMES: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_secs(60);

pub(crate) struct Caller {
    folder: PathBuf,
    words: Vec<String>,
    alone: Instant,
    called: Option<Instant>,
    child: Option<Child>,
    why: Option<String>,
}

fn last(child: &mut Child) -> String {
    let mut text = String::new();
    let _ = child.stdout.take().map(|mut out| out.read_to_string(&mut text));
    text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or(SILENT).to_string()
}

impl Caller {
    pub fn of(ask: &Path) -> Self {
        let near = ask.ancestors().skip(2).take(2).find_map(|folder| Some((folder.to_path_buf(), std::fs::read_to_string(folder.join(FOUND)).ok()?)));
        let (folder, text) = near.unwrap_or_default();
        let words = text.lines().map(str::to_string).filter(|word| !word.is_empty()).collect();
        Self { folder, words, alone: Instant::now(), called: None, child: None, why: None }
    }

    pub fn look(&mut self, is_linked: bool) -> bool {
        let before = self.why.clone();
        if is_linked {
            (self.alone, self.why) = (Instant::now(), None);
        } else if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(status)) if status.success() => (self.child, self.alone) = (None, Instant::now()),
                Ok(Some(_)) => (self.why, self.child) = (Some(last(child)), None),
                Err(why) => (self.why, self.child) = (Some(why.to_string()), None),
            }
        } else if let Some((program, words)) = self.words.split_first() {
            let is_due = self.called.map_or(self.alone.elapsed() >= PATIENCE, |at| at.elapsed() >= AGAIN && self.alone.elapsed() >= PATIENCE);
            if is_due {
                println!("the plus page calls the one who answers");
                self.called = Some(Instant::now());
                let made = Command::new(program).args(words).current_dir(&self.folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn();
                match made {
                    Ok(child) => (self.child, self.why) = (Some(child), None),
                    Err(why) => self.why = Some(why.to_string()),
                }
            } else if self.why.is_none() && self.called.is_some() && self.alone.elapsed() >= COMES {
                self.why = Some(SILENT.into());
            }
        }
        if self.why.is_some() && self.why != before {
            println!("nobody answers: {}", self.why.as_deref().unwrap_or_default());
        }
        self.why != before
    }

    pub fn says(&self) -> String {
        match &self.why {
            _ if self.words.is_empty() => NOBODY.into(),
            None => CALLING.into(),
            Some(why) => format!("Nobody can answer now: {why}. The game tries again every minute."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_who_answers_is_called_once_and_a_refusal_is_said() {
        let root = std::env::temp_dir().join(format!("plus-caller-{}", std::process::id()));
        let ask = root.join("flames/Player/ask");
        std::fs::create_dir_all(&ask).unwrap();
        let mut nobody = Caller::of(&ask);
        nobody.alone -= AGAIN;
        assert!(!nobody.look(false) && nobody.child.is_none() && nobody.says() == NOBODY);
        std::fs::write(root.join(FOUND), "cmd\n/c\necho Claude Code was not found on this PC& exit 1\n").unwrap();
        let mut caller = Caller::of(&ask);
        assert!(!caller.look(false) && caller.child.is_none() && caller.says() == CALLING);
        caller.alone -= PATIENCE;
        assert!(!caller.look(false) && caller.child.is_some());
        let since = Instant::now();
        while !caller.look(false) {
            assert!(since.elapsed() < COMES);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(caller.says().starts_with("Nobody can answer now: Claude Code was not found on this PC. "), "{}", caller.says());
        assert!(!caller.look(false) && caller.child.is_none());
        assert!(caller.look(true) && caller.says() == CALLING);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
