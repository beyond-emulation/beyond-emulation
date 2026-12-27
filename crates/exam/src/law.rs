use crate::record::Record;
use session::Place;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Number(i64),
    Text(String),
    Word(String),
    Sign(&'static str),
}

#[derive(Clone, Debug)]
pub enum Expr {
    Number(i64),
    Text(String),
    Key,
    Unknown,
    Name(String),
    Call(String, Vec<Expr>),
    Byte(Box<Expr>),
    Word(Box<Expr>),
    New(String),
    NewByte(Box<Expr>),
    Now(String),
    NowByte(Box<Expr>),
    At(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Debug)]
pub enum Target {
    Name(String),
    Byte(Expr),
}

#[derive(Clone, Debug)]
pub struct Loop {
    pub var: String,
    pub from: Expr,
    pub to: Expr,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub target: Target,
    pub value: Expr,
    pub when: Option<Expr>,
    pub loops: Vec<Loop>,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Learn {
    pub name: String,
    pub args: Vec<Expr>,
    pub value: Expr,
    pub when: Option<Expr>,
    pub loops: Vec<Loop>,
}

#[derive(Clone, Debug, Default)]
pub struct Theory {
    pub names: Vec<(String, Place, u32)>,
    pub clocks: Vec<(String, Place, u32)>,
    pub defs: HashMap<String, (Vec<String>, Expr)>,
    pub lets: Vec<(String, Expr)>,
    pub learns: Vec<Learn>,
    pub rules: Vec<Rule>,
    pub tables: HashMap<String, HashMap<Vec<i64>, Option<i64>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Unknown(String),
    Silent,
    Fault(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Text(String),
}

pub type Leaning = (Value, bool);

const SIGNS: [&str; 19] = ["..", "==", "!=", "<=", ">=", "(", ")", ",", "@", "+", "-", "*", "/", "%", "<", ">", "=", "[", "]"];
const WORDS: [&str; 16] = ["if", "then", "else", "and", "or", "not", "for", "in", "when", "new", "now", "at", "key", "unknown", "word", "byte"];
const DEEPEST: usize = 64;

fn tokens(line: &str) -> Result<Vec<Token>, String> {
    let letters: Vec<char> = line.chars().collect();
    let mut all = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let letter = letters[at];
        if letter.is_whitespace() {
            at += 1;
        } else if letter == '"' {
            let end = letters[at + 1..].iter().position(|&one| one == '"').ok_or("a text does not end")? + at + 1;
            all.push(Token::Text(letters[at + 1..end].iter().collect()));
            at = end + 1;
        } else if letter.is_ascii_digit() {
            let end = letters[at..].iter().position(|one| !one.is_ascii_alphanumeric()).map_or(letters.len(), |end| end + at);
            let digits: String = letters[at..end].iter().collect();
            let number = match digits.strip_prefix("0x") {
                Some(hex) => i64::from_str_radix(hex, 16),
                None => digits.parse(),
            };
            all.push(Token::Number(number.map_err(|_| format!("{digits} is no number"))?));
            at = end;
        } else if letter.is_ascii_alphabetic() || letter == '_' {
            let mut end = at;
            while end < letters.len() && (letters[end].is_ascii_alphanumeric() || letters[end] == '_' || (letters[end] == '.' && letters.get(end + 1).is_some_and(|next| next.is_ascii_alphabetic()))) {
                end += 1;
            }
            all.push(Token::Word(letters[at..end].iter().collect()));
            at = end;
        } else {
            let rest: String = letters[at..].iter().take(2).collect();
            let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign)).ok_or_else(|| format!("{letter} is not understood"))?;
            all.push(Token::Sign(sign));
            at += sign.len();
        }
    }
    Ok(all)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    nows: Vec<String>,
    any_now: bool,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn is_sign(&self, sign: &str) -> bool {
        matches!(self.peek(), Some(Token::Sign(one)) if *one == sign)
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Token::Word(one)) if one == word)
    }

    fn sign(&mut self, sign: &str) -> Result<(), String> {
        if self.is_sign(sign) {
            self.at += 1;
            return Ok(());
        }
        Err(format!("{sign} is wanted, there is {:?}", self.peek()))
    }

    fn word(&mut self, word: &str) -> Result<(), String> {
        if self.is_word(word) {
            self.at += 1;
            return Ok(());
        }
        Err(format!("{word} is wanted, there is {:?}", self.peek()))
    }

    fn name(&mut self) -> Result<String, String> {
        match self.peek().cloned() {
            Some(Token::Word(word)) if !WORDS.contains(&word.as_str()) => {
                self.at += 1;
                Ok(word)
            }
            other => Err(format!("a name is wanted, there is {other:?}")),
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        if self.is_word("if") {
            self.at += 1;
            let test = self.expr()?;
            self.word("then")?;
            let yes = self.expr()?;
            self.word("else")?;
            let no = self.expr()?;
            return Ok(Expr::If(Box::new(test), Box::new(yes), Box::new(no)));
        }
        self.either()
    }

    fn either(&mut self) -> Result<Expr, String> {
        let mut left = self.both()?;
        while self.is_word("or") {
            self.at += 1;
            left = Expr::Binary("or", Box::new(left), Box::new(self.both()?));
        }
        Ok(left)
    }

    fn both(&mut self) -> Result<Expr, String> {
        let mut left = self.negated()?;
        while self.is_word("and") {
            self.at += 1;
            left = Expr::Binary("and", Box::new(left), Box::new(self.negated()?));
        }
        Ok(left)
    }

    fn negated(&mut self) -> Result<Expr, String> {
        if self.is_word("not") {
            self.at += 1;
            return Ok(Expr::Not(Box::new(self.negated()?)));
        }
        self.compared()
    }

    fn compared(&mut self) -> Result<Expr, String> {
        let left = self.sum()?;
        for sign in ["==", "!=", "<=", ">=", "<", ">"] {
            if self.is_sign(sign) {
                self.at += 1;
                return Ok(Expr::Binary(sign, Box::new(left), Box::new(self.sum()?)));
            }
        }
        Ok(left)
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut left = self.product()?;
        loop {
            let Some(sign) = ["+", "-"].into_iter().find(|sign| self.is_sign(sign)) else { return Ok(left) };
            self.at += 1;
            left = Expr::Binary(sign, Box::new(left), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut left = self.single()?;
        loop {
            let Some(sign) = ["*", "/", "%"].into_iter().find(|sign| self.is_sign(sign)) else { return Ok(left) };
            self.at += 1;
            left = Expr::Binary(sign, Box::new(left), Box::new(self.single()?));
        }
    }

    fn bracketed(&mut self) -> Result<Expr, String> {
        self.sign("(")?;
        let inner = self.expr()?;
        self.sign(")")?;
        Ok(inner)
    }

    fn single(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Token::Number(number)) => {
                self.at += 1;
                Ok(Expr::Number(number))
            }
            Some(Token::Text(text)) => {
                self.at += 1;
                Ok(Expr::Text(text))
            }
            Some(Token::Sign("-")) => {
                self.at += 1;
                Ok(Expr::Neg(Box::new(self.single()?)))
            }
            Some(Token::Sign("(")) => self.bracketed(),
            Some(Token::Sign("@")) => {
                self.at += 1;
                Ok(Expr::Byte(Box::new(self.bracketed()?)))
            }
            Some(Token::Word(word)) => {
                self.at += 1;
                match word.as_str() {
                    "key" => Ok(Expr::Key),
                    "unknown" => Ok(Expr::Unknown),
                    "byte" => Ok(Expr::Byte(Box::new(self.bracketed()?))),
                    "word" => Ok(Expr::Word(Box::new(self.bracketed()?))),
                    "at" => {
                        self.sign("(")?;
                        let name = self.name()?;
                        self.sign(")")?;
                        Ok(Expr::At(name))
                    }
                    "new" | "now" => {
                        self.sign("(")?;
                        let inner = if self.is_sign("@") {
                            self.at += 1;
                            let address = Box::new(self.bracketed()?);
                            if word == "new" {
                                Expr::NewByte(address)
                            } else {
                                self.any_now = true;
                                Expr::NowByte(address)
                            }
                        } else {
                            let name = self.name()?;
                            if word == "new" {
                                Expr::New(name)
                            } else {
                                self.nows.push(name.clone());
                                Expr::Now(name)
                            }
                        };
                        self.sign(")")?;
                        Ok(inner)
                    }
                    _ if WORDS.contains(&word.as_str()) => Err(format!("{word} cannot stand here")),
                    _ if self.is_sign("(") => {
                        self.at += 1;
                        let mut args = Vec::new();
                        while !self.is_sign(")") {
                            args.push(self.expr()?);
                            if !self.is_sign(")") {
                                self.sign(",")?;
                            }
                        }
                        self.at += 1;
                        Ok(Expr::Call(word, args))
                    }
                    _ => Ok(Expr::Name(word)),
                }
            }
            other => Err(format!("a value is wanted, there is {other:?}")),
        }
    }

    fn tail(&mut self) -> Result<(Option<Expr>, Vec<Loop>), String> {
        let mut when = None;
        if self.is_word("when") {
            self.at += 1;
            when = Some(self.expr()?);
        }
        let mut loops = Vec::new();
        while self.is_word("for") {
            self.at += 1;
            let var = self.name()?;
            self.word("in")?;
            let from = self.sum()?;
            self.sign("..")?;
            loops.push(Loop { var, from, to: self.sum()? });
        }
        if self.at != self.tokens.len() {
            return Err(format!("{:?} is left over", self.peek()));
        }
        Ok((when, loops))
    }

    fn placed(&mut self) -> Result<(String, Place, u32), String> {
        let name = self.name()?;
        if self.is_sign("@") {
            self.at += 1;
            let Some(Token::Number(at)) = self.peek().cloned() else { return Err("an address is wanted after @".into()) };
            self.at += 1;
            let bytes = match self.peek() {
                Some(Token::Number(bytes)) if (1..=4).contains(bytes) => *bytes as u32,
                other => return Err(format!("1 to 4 bytes are wanted, there is {other:?}")),
            };
            self.at += 1;
            return Ok((name, Place::new("@", at as u32), bytes));
        }
        let part = match self.peek().cloned() {
            Some(Token::Word(part)) => part,
            other => return Err(format!("a place is wanted, there is {other:?}")),
        };
        self.at += 1;
        self.sign("+")?;
        let offset = match self.peek().cloned() {
            Some(Token::Number(offset)) => offset,
            Some(Token::Word(offset)) => i64::from_str_radix(&offset, 16).map_err(|_| format!("{offset} is no offset"))?,
            other => return Err(format!("an offset is wanted, there is {other:?}")),
        };
        self.at += 1;
        let bytes = match self.peek() {
            Some(Token::Number(bytes)) if (1..=4).contains(bytes) => *bytes as u32,
            other => return Err(format!("1 to 4 bytes are wanted, there is {other:?}")),
        };
        self.at += 1;
        Ok((name, Place::new(&part, offset as u32), bytes))
    }
}

fn hex_offsets(line: &str) -> String {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    if let Some(place) = words.get_mut(2) {
        if let Some((part, offset)) = place.split_once('+') {
            *place = format!("{part} + 0x{offset}");
        } else if let Some(address) = place.strip_prefix('@') {
            *place = format!("@ 0x{address}");
        }
    }
    words.join(" ")
}

impl Theory {
    pub fn parse(text: &str) -> Result<Theory, String> {
        let mut theory = Theory::default();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            let (kind, _) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            if line.is_empty() || kind == "note" {
                continue;
            }
            let odd = |why: String| format!("line {}: {why}: {line}", number + 1);
            let source = if matches!(kind, "name" | "clock") { hex_offsets(line) } else { line.to_string() };
            let mut parser = Parser { tokens: tokens(&source).map_err(odd)?, at: 1, nows: Vec::new(), any_now: false };
            match kind {
                "name" => theory.names.push(parser.placed().map_err(odd)?),
                "clock" => theory.clocks.push(parser.placed().map_err(odd)?),
                "def" => {
                    let name = parser.name().map_err(odd)?;
                    let mut params = Vec::new();
                    parser.sign("(").map_err(odd)?;
                    while !parser.is_sign(")") {
                        params.push(parser.name().map_err(odd)?);
                        if !parser.is_sign(")") {
                            parser.sign(",").map_err(odd)?;
                        }
                    }
                    parser.at += 1;
                    parser.sign("=").map_err(odd)?;
                    let body = parser.expr().map_err(odd)?;
                    parser.tail().map_err(odd)?;
                    theory.defs.insert(name, (params, body));
                }
                "let" => {
                    let name = parser.name().map_err(odd)?;
                    parser.sign("=").map_err(odd)?;
                    let body = parser.expr().map_err(odd)?;
                    parser.tail().map_err(odd)?;
                    theory.lets.push((name, body));
                }
                "learn" => {
                    let name = parser.name().map_err(odd)?;
                    let mut args = Vec::new();
                    parser.sign("(").map_err(odd)?;
                    while !parser.is_sign(")") {
                        args.push(parser.expr().map_err(odd)?);
                        if !parser.is_sign(")") {
                            parser.sign(",").map_err(odd)?;
                        }
                    }
                    parser.at += 1;
                    parser.sign("=").map_err(odd)?;
                    let value = parser.expr().map_err(odd)?;
                    let (when, loops) = parser.tail().map_err(odd)?;
                    theory.tables.entry(name.clone()).or_default();
                    theory.learns.push(Learn { name, args, value, when, loops });
                }
                "rule" => {
                    let target = if parser.is_sign("@") {
                        parser.at += 1;
                        Target::Byte(parser.bracketed().map_err(odd)?)
                    } else {
                        Target::Name(parser.name().map_err(odd)?)
                    };
                    parser.sign("=").map_err(odd)?;
                    let value = parser.expr().map_err(odd)?;
                    let (when, loops) = parser.tail().map_err(odd)?;
                    theory.rules.push(Rule { target, value, when, loops, text: line.to_string() });
                }
                _ => return Err(odd("the line begins with none of name, clock, def, let, learn, rule, note".into())),
            }
            if kind != "learn" {
                if parser.any_now {
                    return Err(odd("reads the original's memory outside a learn line".into()));
                }
                if let Some(read) = parser.nows.iter().find(|read| !theory.clocks.iter().any(|clock| &clock.0 == *read)) {
                    return Err(odd(format!("reads {read} of the original, which is no clock")));
                }
            }
        }
        for rule in &theory.rules {
            if let Target::Name(name) = &rule.target {
                if !theory.names.iter().any(|one| &one.0 == name) {
                    return Err(format!("the rule for {name} has no name line"));
                }
            }
        }
        Ok(theory)
    }

    pub fn bind(&self, record: &Record) -> Result<Bound, String> {
        let mut bound = Bound::default();
        for (list, clock) in [(&self.names, false), (&self.clocks, true)] {
            for (name, place, bytes) in list {
                let at = record.address(place).ok_or_else(|| format!("{} is not loaded in {}", place.part, record.name))?;
                bound.names.insert(name.clone(), (at, *bytes, clock));
            }
        }
        Ok(bound)
    }
}

#[derive(Default)]
pub struct Bound {
    pub names: HashMap<String, (u32, u32, bool)>,
}

#[derive(Clone, Copy)]
pub struct Scope<'a> {
    pub theory: &'a Theory,
    pub bound: &'a Bound,
    pub memory: &'a [u8],
    pub leaning: &'a [bool],
    pub next: &'a [u8],
    pub learning: bool,
    pub key: &'a str,
    pub lets: &'a HashMap<String, Result<Leaning, Stop>>,
    pub pending: &'a HashMap<u32, (u8, bool)>,
}

fn int(value: &Leaning) -> Result<i64, Stop> {
    match &value.0 {
        Value::Int(number) => Ok(*number),
        Value::Text(text) => Err(Stop::Fault(format!("\"{text}\" is no number"))),
    }
}

impl Scope<'_> {
    fn read(&self, from: &[u8], at: i64, bytes: u32, pending: bool) -> Result<Leaning, Stop> {
        let mut value = 0i64;
        let mut leans = false;
        for byte in 0..bytes as i64 {
            let here = usize::try_from(at + byte).ok().filter(|&here| here < from.len()).ok_or_else(|| Stop::Fault(format!("address {at:X} lies outside the memory")))?;
            let (one, lean) = match self.pending.get(&(here as u32)).filter(|_| pending) {
                Some(&(one, lean)) => (one, lean),
                None => (from[here], std::ptr::eq(from, self.memory) && self.leaning[here]),
            };
            value |= (one as i64) << (8 * byte);
            leans |= lean;
        }
        Ok((Value::Int(value), leans))
    }

    pub fn named(&self, name: &str) -> Result<(u32, u32, bool), Stop> {
        self.bound.names.get(name).copied().ok_or_else(|| Stop::Fault(format!("{name} is not known")))
    }

    pub fn eval(&self, expr: &Expr, locals: &[(String, Leaning)], depth: usize) -> Result<Leaning, Stop> {
        if depth > DEEPEST {
            return Err(Stop::Fault("a def calls itself without end".into()));
        }
        let eval = |inner: &Expr| self.eval(inner, locals, depth);
        match expr {
            Expr::Number(number) => Ok((Value::Int(*number), false)),
            Expr::Text(text) => Ok((Value::Text(text.clone()), false)),
            Expr::Key => Ok((Value::Text(self.key.to_string()), false)),
            Expr::Unknown => Err(Stop::Unknown("the law says it was not shown".into())),
            Expr::Name(name) => {
                if let Some(local) = locals.iter().rev().find(|local| &local.0 == name) {
                    return Ok(local.1.clone());
                }
                if let Some(kept) = self.lets.get(name) {
                    return kept.clone();
                }
                let (at, bytes, clock) = self.named(name)?;
                let mut value = self.read(self.memory, at as i64, bytes, false)?;
                value.1 |= clock;
                Ok(value)
            }
            Expr::At(name) => Ok((Value::Int(self.named(name)?.0 as i64), false)),
            Expr::Byte(address) | Expr::Word(address) | Expr::NewByte(address) => {
                let at = eval(address)?;
                let bytes = if matches!(expr, Expr::Word(_)) { 2 } else { 1 };
                let mut value = self.read(self.memory, int(&at)?, bytes, matches!(expr, Expr::NewByte(_)))?;
                value.1 |= at.1;
                Ok(value)
            }
            Expr::New(name) => {
                let (at, bytes, _) = self.named(name)?;
                self.read(self.memory, at as i64, bytes, true)
            }
            Expr::Now(name) => {
                let (at, bytes, clock) = self.named(name)?;
                if !clock && !self.learning {
                    return Err(Stop::Fault(format!("{name} of the original is read outside a learn line")));
                }
                let value = self.read(self.next, at as i64, bytes, false)?;
                Ok((value.0, true))
            }
            Expr::NowByte(address) => {
                if !self.learning {
                    return Err(Stop::Fault("the original's memory is read outside a learn line".into()));
                }
                let at = eval(address)?;
                let value = self.read(self.next, int(&at)?, 1, false)?;
                Ok((value.0, true))
            }
            Expr::Not(inner) => {
                let value = eval(inner)?;
                Ok((Value::Int((int(&value)? == 0) as i64), value.1))
            }
            Expr::Neg(inner) => {
                let value = eval(inner)?;
                Ok((Value::Int(-int(&value)?), value.1))
            }
            Expr::If(test, yes, no) => {
                let test = eval(test)?;
                let mut value = if int(&test)? != 0 { eval(yes)? } else { eval(no)? };
                value.1 |= test.1;
                Ok(value)
            }
            Expr::Binary(sign, left, right) => {
                let left = eval(left)?;
                if *sign == "and" || *sign == "or" {
                    let first = int(&left)? != 0;
                    if first != (*sign == "and") {
                        return Ok((Value::Int(first as i64), left.1));
                    }
                    let right = eval(right)?;
                    return Ok((Value::Int((int(&right)? != 0) as i64), left.1 || right.1));
                }
                let right = eval(right)?;
                let leans = left.1 || right.1;
                if *sign == "==" || *sign == "!=" {
                    return Ok((Value::Int(((left.0 == right.0) == (*sign == "==")) as i64), leans));
                }
                let (a, b) = (int(&left)?, int(&right)?);
                let value = match *sign {
                    "+" => a.wrapping_add(b),
                    "-" => a.wrapping_sub(b),
                    "*" => a.wrapping_mul(b),
                    "/" | "%" if b == 0 => return Err(Stop::Fault("a division by nothing".into())),
                    "/" => a.div_euclid(b),
                    "%" => a.rem_euclid(b),
                    "<" => (a < b) as i64,
                    "<=" => (a <= b) as i64,
                    ">" => (a > b) as i64,
                    ">=" => (a >= b) as i64,
                    _ => return Err(Stop::Fault(format!("{sign} is not known"))),
                };
                Ok((Value::Int(value), leans))
            }
            Expr::Call(name, args) if name == "shown" => {
                let Some(Expr::Name(table)) = args.first() else { return Err(Stop::Fault("shown wants a learned name first".into())) };
                let table = self.theory.tables.get(table).ok_or_else(|| Stop::Fault(format!("{table} is not learned")))?;
                let mut key = Vec::new();
                let mut leans = false;
                for arg in &args[1..] {
                    let value = eval(arg)?;
                    leans |= value.1;
                    key.push(int(&value)?);
                }
                Ok((Value::Int(matches!(table.get(&key), Some(Some(_))) as i64), leans))
            }
            Expr::Call(name, args) => {
                let mut values = Vec::new();
                for arg in args {
                    values.push(eval(arg)?);
                }
                if let Some((params, body)) = self.theory.defs.get(name) {
                    if params.len() != values.len() {
                        return Err(Stop::Fault(format!("{name} takes {} values", params.len())));
                    }
                    let inner: Vec<(String, Leaning)> = params.iter().cloned().zip(values).collect();
                    return self.eval(body, &inner, depth + 1);
                }
                let table = self.theory.tables.get(name).ok_or_else(|| Stop::Fault(format!("{name} is not known")))?;
                let leans = values.iter().any(|value| value.1);
                let key: Vec<i64> = values.iter().map(int).collect::<Result<_, _>>()?;
                match table.get(&key) {
                    Some(Some(value)) => Ok((Value::Int(*value), leans)),
                    Some(None) => Err(Stop::Silent),
                    None => Err(Stop::Unknown(format!("{name}{key:?} was never shown"))),
                }
            }
        }
    }

    pub fn each(&self, loops: &[Loop], locals: &mut Vec<(String, Leaning)>, run: &mut dyn FnMut(&[(String, Leaning)]) -> Result<(), Stop>) -> Result<(), Stop> {
        let Some((first, rest)) = loops.split_first() else { return run(locals) };
        let from = self.eval(&first.from, locals, 0)?;
        let to = self.eval(&first.to, locals, 0)?;
        for value in int(&from)?..int(&to)? {
            locals.push((first.var.clone(), (Value::Int(value), from.1 || to.1)));
            let done = self.each(rest, locals, run);
            locals.pop();
            done?;
        }
        Ok(())
    }
}
