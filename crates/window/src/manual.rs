use game::Game;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manual {
    file: String,
    pub label: String,
    #[serde(default)]
    before: usize,
    pub chapters: Vec<(String, usize)>,
    #[serde(skip)]
    pub path: Option<PathBuf>,
    #[serde(skip)]
    leaf: PathBuf,
}

fn address(path: &std::path::Path) -> String {
    let mut out = String::from("file:///");
    for byte in path.display().to_string().replace('\\', "/").bytes() {
        if byte.is_ascii_alphanumeric() || b"/:._-".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

impl Manual {
    pub fn find(&mut self, game: &Game) {
        let beside = game.out.parent().map(|root| root.join(&self.file));
        self.path = std::iter::once(game.path(&self.file)).chain(beside).find(|path| path.is_file())
            .and_then(|path| std::path::absolute(path).ok());
        self.leaf = std::path::absolute(game.out.join("manual.html")).unwrap_or_default();
    }

    pub fn leaf(&self, page: usize) -> Result<PathBuf, String> {
        let path = self.path.as_ref().ok_or("no manual")?;
        let to = format!("{}#page={}", address(path), page + self.before);
        let text = format!("<!doctype html><meta charset=\"utf-8\"><title>{}</title><meta http-equiv=\"refresh\" content=\"0; url={to}\"><a href=\"{to}\">{}</a>\n", self.label, self.label);
        game::write(&self.leaf, text.as_bytes())?;
        Ok(self.leaf.clone())
    }
}
