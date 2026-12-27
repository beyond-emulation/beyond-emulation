const SHORT: &str = "the saved moment is cut short";

#[derive(Default)]
pub struct Put(Vec<u8>);

impl Put {
    pub fn number(&mut self, value: impl Into<u64>) {
        self.0.extend_from_slice(&value.into().to_le_bytes());
    }

    pub fn option(&mut self, value: Option<u64>) {
        self.list(value);
    }

    pub fn list(&mut self, values: impl IntoIterator<Item = u64>) {
        let values: Vec<u64> = values.into_iter().collect();
        self.number(values.len() as u64);
        values.into_iter().for_each(|value| self.number(value));
    }

    pub fn bytes(&mut self, data: &[u8]) {
        self.number(data.len() as u64);
        self.0.extend_from_slice(data);
    }

    pub fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

pub struct Take<'a>(&'a [u8]);

impl<'a> Take<'a> {
    pub fn new(data: &'a [u8]) -> Take<'a> {
        Take(data)
    }

    fn part(&mut self, size: usize) -> Result<&'a [u8], String> {
        let (part, rest) = self.0.split_at_checked(size).ok_or(SHORT)?;
        self.0 = rest;
        Ok(part)
    }

    pub fn number(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.part(8)?.try_into().map_err(|_| SHORT)?))
    }

    pub fn flag(&mut self) -> Result<bool, String> {
        match self.number()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(format!("{other} is not yes or no")),
        }
    }

    pub fn small<T: TryFrom<u64>>(&mut self) -> Result<T, String> {
        self.number()?.try_into().map_err(|_| "a number in the saved moment is too large".to_string())
    }

    pub fn list(&mut self) -> Result<Vec<u64>, String> {
        (0..self.number()?).map(|_| self.number()).collect()
    }

    pub fn option(&mut self) -> Result<Option<u64>, String> {
        Ok(self.list()?.first().copied())
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], String> {
        let size = self.small()?;
        self.part(size)
    }

    pub fn text(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|e| e.to_string())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
