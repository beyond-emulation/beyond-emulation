pub struct Args {
    words: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Args {
    pub fn read(all: &[String], valued: &[&str], plain: &[&str]) -> Result<Args, String> {
        let (mut words, mut options) = (Vec::new(), Vec::new());
        let mut left = all.iter();
        while let Some(word) = left.next() {
            match word.strip_prefix("--") {
                Some(name) if valued.contains(&name) => {
                    let value = left.next().ok_or(format!("--{name} needs something after it"))?;
                    options.push((name.to_string(), Some(value.clone())));
                }
                Some(name) if plain.contains(&name) => options.push((name.to_string(), None)),
                Some(name) => {
                    let known: Vec<String> = valued.iter().chain(plain).map(|name| format!("--{name}")).collect();
                    return Err(format!("--{name} is not known here; known are {}", known.join(" ")));
                }
                None => words.push(word.clone()),
            }
        }
        Ok(Args { words, options })
    }

    pub fn has(&self, name: &str) -> bool {
        self.options.iter().any(|option| option.0 == name)
    }

    pub fn after(&self, name: &str) -> Option<&str> {
        self.options.iter().find(|option| option.0 == name)?.1.as_deref()
    }

    pub fn every<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.options.iter().filter(move |option| option.0 == name).filter_map(|option| option.1.as_deref())
    }

    pub fn number(&self, name: &str) -> Result<Option<u64>, String> {
        self.after(name).map(|text| text.parse().map_err(|_| format!("--{name} {text}: that is no number"))).transpose()
    }

    pub fn word(&self, at: usize) -> Option<&str> {
        self.words.get(at).map(String::as_str)
    }

    pub fn need(&self, at: usize, what: &str) -> Result<&str, String> {
        self.word(at).ok_or(format!("{what} is missing"))
    }

    pub fn from(&self, at: usize) -> &[String] {
        self.words.get(at..).unwrap_or_default()
    }
}
