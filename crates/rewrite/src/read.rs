use crate::cpu::{ADJUST, CARRY, DIRECTION, INTERRUPTS, OVERFLOW, PARITY, SIGN, ZERO};
use crate::tree::*;
use session::{Place, Register};
use std::collections::HashMap;

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Name(String),
    Number(i64),
    Sign(&'static str),
}

#[derive(Clone)]
enum Kind {
    Plain { bytes: u8, signed: bool },
    Record(String),
}

#[derive(Clone)]
struct Shape {
    kind: Kind,
    each: Option<i64>,
}

struct Record {
    size: i64,
    fields: HashMap<String, (Shape, i64)>,
}

#[derive(Clone)]
struct Named {
    shape: Shape,
    segment: Expr,
    offset: Expr,
}

#[derive(Default)]
struct Reader {
    tokens: Vec<(Token, usize)>,
    at: usize,
    constants: HashMap<String, i64>,
    records: HashMap<String, Record>,
    places: HashMap<String, Named>,
    services: Vec<Service>,
    exits: Vec<(String, u32)>,
    functions: HashMap<String, (usize, usize)>,
    scopes: Vec<HashMap<String, usize>>,
    slots: usize,
}

type Read<T> = Result<T, String>;

const SIGNS: [&str; 46] = [
    "<<=", ">>=", "..=", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "..", "{", "}", "(", ")", "[", "]", ";", ":", ",", ".", "@",
    "=", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~",
];
const UPDATES: [(&str, Op); 10] = [
    ("+=", Op::Add),
    ("-=", Op::Sub),
    ("*=", Op::Mul),
    ("/=", Op::Div),
    ("%=", Op::Rem),
    ("&=", Op::And),
    ("|=", Op::Or),
    ("^=", Op::Xor),
    ("<<=", Op::Shl),
    (">>=", Op::Shr),
];
const LEVELS: [&[(&str, Op)]; 7] = [
    &[("==", Op::Same), ("!=", Op::Other), ("<=", Op::AtMost), (">=", Op::AtLeast), ("<", Op::Less), (">", Op::More)],
    &[("|", Op::Or)],
    &[("^", Op::Xor)],
    &[("&", Op::And)],
    &[("<<", Op::Shl), (">>", Op::Shr)],
    &[("+", Op::Add), ("-", Op::Sub)],
    &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
];
const FLAGS: [(&str, u32); 8] = [
    ("carry", CARRY),
    ("zero", ZERO),
    ("sign", SIGN),
    ("overflow", OVERFLOW),
    ("parity", PARITY),
    ("adjust", ADJUST),
    ("direction", DIRECTION),
    ("interrupts", INTERRUPTS),
];
const OWN: [(&str, Own, usize); 18] = [
    ("signed", Own::Signed, 1),
    ("signed8", Own::Signed8, 1),
    ("low", Own::Low, 1),
    ("high", Own::High, 1),
    ("word", Own::Word, 1),
    ("byte", Own::Byte, 1),
    ("min", Own::Min, 2),
    ("max", Own::Max, 2),
    ("abs", Own::Abs, 1),
    ("compare", Own::Compare, 2),
    ("compare8", Own::Compare8, 2),
    ("added", Own::Added, 2),
    ("added8", Own::Added8, 2),
    ("tested", Own::Tested, 1),
    ("tested8", Own::Tested8, 1),
    ("copy", Own::Copy, 5),
    ("fill", Own::Fill, 4),
    ("fill_words", Own::FillWords, 4),
];
const SEGMENTS: [&str; 6] = ["ds", "es", "ss", "cs", "fs", "gs"];
pub const HEAD: &str = "routine ";

fn tokens(text: &str) -> Read<Vec<(Token, usize)>> {
    let mut all = Vec::new();
    for (line, text) in text.lines().enumerate().map(|(at, text)| (at + 1, text)) {
        let mut rest = text.trim_start();
        while !rest.is_empty() && !rest.starts_with("//") {
            let first = rest.chars().next().unwrap_or_default();
            let (token, size) = if first.is_ascii_digit() {
                let size = rest.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(rest.len());
                let digits = rest[..size].replace('_', "").to_ascii_lowercase();
                let number = match digits.strip_prefix("0x") {
                    Some(hex) => i64::from_str_radix(hex, 16),
                    None => digits.parse(),
                };
                (Token::Number(number.map_err(|_| format!("line {line}: {} is no number", &rest[..size]))?), size)
            } else if first.is_ascii_alphabetic() || first == '_' {
                let size = rest.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(rest.len());
                (Token::Name(rest[..size].to_string()), size)
            } else if first == '\'' {
                let letter = rest.as_bytes().get(1).copied().filter(|_| rest.as_bytes().get(2) == Some(&b'\''));
                (Token::Number(letter.ok_or(format!("line {line}: a letter is written 'A'"))? as i64), 3)
            } else {
                let sign = SIGNS.into_iter().find(|sign| rest.starts_with(sign)).ok_or(format!("line {line}: {first} has no meaning here"))?;
                (Token::Sign(sign), sign.len())
            };
            all.push((token, line));
            rest = rest[size..].trim_start();
        }
    }
    Ok(all)
}

pub fn head(text: &str) -> Read<(String, Place)> {
    let first = text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with("//")).unwrap_or_default();
    let told = first.strip_prefix(HEAD).and_then(|rest| rest.split(';').next()?.split_once(" at "));
    let (name, place) = told.ok_or("the first line must read: routine NAME at PART+OFFSET;")?;
    Ok((name.trim().to_string(), place.parse()?))
}

fn number(it: &Expr) -> Option<i64> {
    match it {
        Expr::Number(value) => Some(*value),
        Expr::Minus(a) => Some(-number(a)?),
        Expr::Two(op, a, b) => crate::mill::two(*op, number(a)?, number(b)?).ok(),
        _ => None,
    }
}

fn plus(a: Expr, b: Expr) -> Expr {
    match (number(&a), number(&b)) {
        (Some(a), Some(b)) => Expr::Number(a + b),
        (Some(0), _) => b,
        (_, Some(0)) => a,
        _ => Expr::Two(Op::Add, Box::new(a), Box::new(b)),
    }
}

impl Reader {
    fn line(&self) -> usize {
        self.tokens.get(self.at).or(self.tokens.last()).map_or(0, |token| token.1)
    }

    fn wrong<T>(&self, why: impl std::fmt::Display) -> Read<T> {
        Err(format!("line {}: {why}", self.line()))
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|token| &token.0)
    }

    fn sees(&self, sign: &str) -> bool {
        matches!(self.peek(), Some(Token::Sign(there)) if *there == sign)
    }

    fn is(&mut self, sign: &str) -> bool {
        let there = self.sees(sign);
        self.at += there as usize;
        there
    }

    fn want(&mut self, sign: &str) -> Read<()> {
        match self.is(sign) {
            true => Ok(()),
            false => self.wrong(format!("{sign} is missing")),
        }
    }

    fn word(&mut self, word: &str) -> bool {
        let there = matches!(self.peek(), Some(Token::Name(name)) if name == word);
        self.at += there as usize;
        there
    }

    fn name(&mut self) -> Read<String> {
        match self.peek().cloned() {
            Some(Token::Name(name)) => {
                self.at += 1;
                Ok(name)
            }
            _ => self.wrong("a name is missing"),
        }
    }

    fn constant(&mut self) -> Read<i64> {
        let value = self.expr()?;
        number(&value).map_or_else(|| self.wrong("only a number known beforehand can stand here"), Ok)
    }

    fn shape(&mut self) -> Read<Shape> {
        let many = self.is("[");
        let name = self.name()?;
        let plain = |bytes, signed| Kind::Plain { bytes, signed };
        let (kind, size) = match name.as_str() {
            "byte" => (plain(1, false), 1),
            "word" => (plain(2, false), 2),
            "long" => (plain(4, false), 4),
            "sbyte" => (plain(1, true), 1),
            "sword" => (plain(2, true), 2),
            _ => match self.records.get(&name) {
                Some(record) => (Kind::Record(name), record.size),
                None => return self.wrong(format!("{name} is no kind of value")),
            },
        };
        let mut each = many.then_some(size);
        if many {
            if self.is(";") {
                each = Some(self.constant()?);
            }
            self.want("]")?;
        }
        Ok(Shape { kind, each })
    }

    fn segment(&mut self) -> Read<Expr> {
        let segment = self.unary()?;
        self.want(":")?;
        Ok(segment)
    }

    fn reach(&mut self, name: &str, from: Named) -> Read<Expr> {
        let Named { mut shape, segment, mut offset } = from;
        loop {
            if self.is("[") {
                let index = self.expr()?;
                self.want("]")?;
                let Some(each) = shape.each.take() else { return self.wrong(format!("{name} is no row, it takes no [ ]")) };
                let step = match (number(&index), each) {
                    (Some(index), _) => Expr::Number(index * each),
                    (None, 1) => index,
                    _ => Expr::Two(Op::Mul, Box::new(index), Box::new(Expr::Number(each))),
                };
                offset = plus(offset, step);
            } else if self.is(".") {
                let field = self.name()?;
                let Kind::Record(record) = &shape.kind else { return self.wrong(format!("{name} has no fields")) };
                let Some((next, at)) = self.records[record].fields.get(&field).filter(|_| shape.each.is_none()) else {
                    return self.wrong(format!("{record} has no field {field}, or a row needs [ ] first"));
                };
                offset = plus(offset, Expr::Number(*at));
                shape = next.clone();
            } else {
                break;
            }
        }
        match shape {
            Shape { kind: Kind::Plain { bytes, signed }, each: None } => Ok(Expr::Memory(Box::new(Memory { bytes, signed, segment, offset }))),
            _ => self.wrong(format!("{name} is a row or a record: say which value of it")),
        }
    }

    fn expr(&mut self) -> Read<Expr> {
        let mut a = self.both()?;
        while self.is("||") {
            a = Expr::Either(Box::new(a), Box::new(self.both()?));
        }
        Ok(a)
    }

    fn both(&mut self) -> Read<Expr> {
        let mut a = self.level(0)?;
        while self.is("&&") {
            a = Expr::Both(Box::new(a), Box::new(self.level(0)?));
        }
        Ok(a)
    }

    fn level(&mut self, level: usize) -> Read<Expr> {
        let Some(ops) = LEVELS.get(level) else { return self.unary() };
        let mut a = self.level(level + 1)?;
        while let Some(&(sign, op)) = ops.iter().find(|op| self.sees(op.0)) {
            self.want(sign)?;
            a = Expr::Two(op, Box::new(a), Box::new(self.level(level + 1)?));
        }
        Ok(a)
    }

    fn unary(&mut self) -> Read<Expr> {
        if self.is("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.is("~") {
            return Ok(Expr::Flip(Box::new(self.unary()?)));
        }
        if self.is("-") {
            return Ok(Expr::Minus(Box::new(self.unary()?)));
        }
        if self.is("(") {
            let inside = self.expr()?;
            self.want(")")?;
            return Ok(inside);
        }
        if let Some(Token::Number(value)) = self.peek() {
            let value = *value;
            self.at += 1;
            return Ok(Expr::Number(value));
        }
        let name = self.name()?;
        if let Some(slot) = self.scopes.iter().rev().find_map(|scope| scope.get(&name)) {
            return Ok(Expr::Local(*slot));
        }
        let sizes = [("byte", 1, false), ("word", 2, false), ("long", 4, false), ("sbyte", 1, true), ("sword", 2, true)];
        if let Some(&(_, bytes, signed)) = sizes.iter().find(|size| size.0 == name) {
            if self.is("[") {
                let segment = self.segment()?;
                let offset = self.expr()?;
                self.want("]")?;
                return Ok(Expr::Memory(Box::new(Memory { bytes, signed, segment, offset })));
            }
        }
        if let Some(&(_, own, takes)) = OWN.iter().find(|own| own.0 == name) {
            self.want("(")?;
            let mut all = Vec::new();
            while all.len() < takes {
                let near = match own {
                    Own::Copy => all.len() == 0 || all.len() == 2,
                    Own::Fill | Own::FillWords => all.is_empty(),
                    _ => false,
                };
                if near {
                    all.push(self.segment()?);
                }
                all.push(self.expr()?);
                if all.len() < takes {
                    self.want(",")?;
                }
            }
            self.want(")")?;
            return Ok(Expr::Own(own, all));
        }
        if let Some(&value) = self.constants.get(&name) {
            return Ok(Expr::Number(value));
        }
        if let Some(place) = self.places.get(&name).cloned() {
            return self.reach(&name, place);
        }
        if self.records.contains_key(&name) {
            self.want("[")?;
            let segment = self.segment()?;
            let offset = self.expr()?;
            self.want("]")?;
            let shape = Shape { kind: Kind::Record(name.clone()), each: None };
            return self.reach(&name, Named { shape, segment, offset });
        }
        if let Some(&(which, takes)) = self.functions.get(&name) {
            self.want("(")?;
            let mut all = Vec::new();
            while !self.is(")") {
                all.push(self.expr()?);
                if !self.sees(")") {
                    self.want(",")?;
                }
            }
            if all.len() != takes {
                return self.wrong(format!("{name} takes {takes} values, not {}", all.len()));
            }
            return Ok(Expr::Call(which, all));
        }
        if let Some(&(_, flag)) = FLAGS.iter().find(|flag| flag.0 == name) {
            return Ok(Expr::Flag(flag));
        }
        match name.as_str() {
            "true" => return Ok(Expr::Number(1)),
            "false" => return Ok(Expr::Number(0)),
            "pop" => {
                self.want("(")?;
                self.want(")")?;
                return Ok(Expr::Pop);
            }
            _ => {}
        }
        match name.parse::<Register>() {
            Ok(register) if name.len() == 2 || name.starts_with('e') => Ok(Expr::Register(register)),
            _ => self.wrong(format!("{name} is not known")),
        }
    }

    fn slot(&mut self, name: &str) -> usize {
        self.slots += 1;
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), self.slots - 1);
        }
        self.slots - 1
    }

    fn block(&mut self) -> Read<Vec<Stmt>> {
        self.want("{")?;
        self.scopes.push(HashMap::new());
        let mut all = Vec::new();
        while !self.is("}") {
            if self.peek().is_none() {
                return self.wrong("} is missing");
            }
            all.push(self.stmt()?);
        }
        self.scopes.pop();
        Ok(all)
    }

    fn arms(&mut self) -> Read<Vec<Arm>> {
        self.want("{")?;
        let mut arms = Vec::new();
        while !self.is("}") {
            let mut values = Vec::new();
            if !self.word("_") {
                loop {
                    let from = self.level(2).map(|value| number(&value))?;
                    let Some(from) = from else { return self.wrong("a case is a number known beforehand") };
                    let to = if self.is("..=") { self.level(2).map(|value| number(&value))?.unwrap_or(from) } else { from };
                    values.push((from, to));
                    if !self.is("|") {
                        break;
                    }
                }
            }
            self.want("=>")?;
            let body = if self.sees("{") { self.block()? } else { vec![self.stmt()?] };
            self.is(",");
            arms.push(Arm { values, body });
        }
        Ok(arms)
    }

    fn stmt(&mut self) -> Read<Stmt> {
        let line = self.line();
        let what = self.what()?;
        Ok(Stmt { line, what })
    }

    fn what(&mut self) -> Read<What> {
        if self.word("let") {
            let name = self.name()?;
            self.want("=")?;
            let value = self.expr()?;
            self.want(";")?;
            return Ok(What::Set(Target::Local(self.slot(&name)), value));
        }
        if self.word("if") {
            let (on, yes) = (self.expr()?, self.block()?);
            let no = match self.word("else") {
                true if matches!(self.peek(), Some(Token::Name(name)) if name == "if") => vec![self.stmt()?],
                true => self.block()?,
                false => Vec::new(),
            };
            return Ok(What::If(on, yes, no));
        }
        if self.word("while") {
            return Ok(What::While(self.expr()?, self.block()?));
        }
        if self.word("loop") {
            return Ok(What::Loop(self.block()?));
        }
        if self.word("for") {
            let name = self.name()?;
            if !self.word("in") {
                return self.wrong("in is missing");
            }
            let from = self.expr()?;
            let last = self.is("..=");
            if !last {
                self.want("..")?;
            }
            let to = self.expr()?;
            self.scopes.push(HashMap::new());
            let slot = self.slot(&name);
            self.slots += 1;
            let body = self.block()?;
            self.scopes.pop();
            return Ok(What::For { slot, from, to, last, body });
        }
        if self.word("match") {
            let on = self.expr()?;
            self.slots += 1;
            let slot = self.slots - 1;
            return Ok(What::Match { slot, on, arms: self.arms()? });
        }
        let what = if self.word("break") {
            What::Break
        } else if self.word("continue") {
            What::Continue
        } else if self.word("return") {
            What::Return(if self.sees(";") { None } else { Some(self.expr()?) })
        } else if self.word("leave") {
            let name = self.name()?;
            match self.exits.iter().position(|exit| exit.0 == name) {
                Some(which) => What::Leave(which),
                None => return self.wrong(format!("there is no exit {name}")),
            }
        } else if self.word("push") {
            self.want("(")?;
            let value = self.expr()?;
            self.want(")")?;
            What::Push(value)
        } else if let Some(which) = self.service() {
            What::Service(which)
        } else {
            let to = self.expr()?;
            let set = self.is("=");
            let update = UPDATES.iter().find(|update| self.sees(update.0)).copied();
            let target = match &to {
                Expr::Local(slot) => Some(Target::Local(*slot)),
                Expr::Register(register) => Some(Target::Register(*register)),
                Expr::Flag(flag) => Some(Target::Flag(*flag)),
                Expr::Memory(memory) => Some(Target::Memory(memory.clone())),
                _ => None,
            };
            match (target, set, update) {
                (Some(target), true, _) => What::Set(target, self.expr()?),
                (Some(target), _, Some((sign, op))) => {
                    self.want(sign)?;
                    What::Update(target, op, self.expr()?)
                }
                (_, false, None) => What::Do(to),
                _ => return self.wrong("this cannot be given a value"),
            }
        };
        self.want(";")?;
        Ok(what)
    }

    fn service(&mut self) -> Option<usize> {
        let Some(Token::Name(name)) = self.peek() else { return None };
        let which = self.services.iter().position(|service| service.name == *name)?;
        let called = matches!(self.tokens.get(self.at + 1), Some((Token::Sign("("), _))) && matches!(self.tokens.get(self.at + 2), Some((Token::Sign(")"), _)));
        self.at += if called { 3 } else { return None };
        Some(which)
    }

    fn new_name(&mut self) -> Read<String> {
        let name = self.name()?;
        let known = self.constants.contains_key(&name) || self.places.contains_key(&name) || self.records.contains_key(&name) || self.services.iter().any(|service| service.name == name);
        let taken = OWN.iter().any(|own| own.0 == name) || FLAGS.iter().any(|flag| flag.0 == name) || name.parse::<Register>().is_ok() && name.len() == 2;
        match known || taken {
            true => self.wrong(format!("the name {name} is taken")),
            false => Ok(name),
        }
    }

    fn function(&mut self, name: &str, bodies: &mut Vec<Function>) -> Read<()> {
        let (which, takes) = self.functions[name];
        self.scopes = vec![HashMap::new()];
        self.slots = 0;
        self.want("(")?;
        while !self.is(")") {
            let name = self.name()?;
            self.slot(&name);
            if !self.sees(")") {
                self.want(",")?;
            }
        }
        let body = self.block()?;
        bodies[which] = Function { name: name.to_string(), takes, slots: self.slots, body };
        Ok(())
    }

    fn find_functions(&mut self) -> usize {
        let names = |at: usize| match self.tokens.get(at) {
            Some((Token::Name(name), _)) => Some(name.clone()),
            _ => None,
        };
        for at in 0..self.tokens.len() {
            if names(at).as_deref() == Some("fn") {
                if let Some(name) = names(at + 1) {
                    let list = self.tokens[at + 2..].iter().take_while(|token| token.0 != Token::Sign(")"));
                    let takes = list.filter(|token| matches!(token.0, Token::Name(_))).count();
                    let which = self.functions.len() + 1;
                    self.functions.insert(name, (which, takes));
                }
            }
        }
        self.functions.len()
    }
}

pub fn routine(text: &str) -> Read<Routine> {
    let (name, place) = head(text)?;
    let start = text.lines().position(|line| line.trim().starts_with(HEAD)).unwrap_or(0);
    let blanked: String = text.lines().enumerate().map(|(at, line)| if at <= start { "\n".to_string() } else { format!("{line}\n") }).collect();
    let mut reader = Reader { tokens: tokens(&blanked)?, ..Reader::default() };
    let count = reader.find_functions();
    let empty = Function { name: name.clone(), takes: 0, slots: 0, body: Vec::new() };
    let mut functions = vec![empty; count + 1];
    let mut main = false;
    while reader.peek().is_some() {
        if reader.sees("{") {
            if std::mem::replace(&mut main, true) {
                return reader.wrong("there is a second main part");
            }
            (reader.scopes, reader.slots) = (vec![HashMap::new()], 0);
            functions[0].body = reader.block()?;
            functions[0].slots = reader.slots;
            continue;
        }
        let word = reader.name()?;
        match word.as_str() {
            "const" => {
                let name = reader.new_name()?;
                reader.want("=")?;
                let value = reader.constant()?;
                reader.constants.insert(name, value);
                reader.want(";")?;
            }
            "record" => {
                let name = reader.new_name()?;
                let size = reader.constant()?;
                let mut fields = HashMap::new();
                reader.want("{")?;
                while !reader.is("}") {
                    let field = reader.name()?;
                    reader.want(":")?;
                    let shape = reader.shape()?;
                    reader.want("@")?;
                    fields.insert(field, (shape, reader.constant()?));
                    reader.is(",");
                }
                reader.records.insert(name, Record { size, fields });
            }
            "place" => {
                let name = reader.new_name()?;
                reader.want(":")?;
                let shape = reader.shape()?;
                reader.want("=")?;
                let segment = reader.segment()?;
                let offset = reader.expr()?;
                reader.places.insert(name, Named { shape, segment, offset });
                reader.want(";")?;
            }
            "service" => {
                let name = reader.new_name()?;
                reader.want("=")?;
                let site = reader.constant()? as u32;
                let after = if reader.is("->") { Some(reader.constant()? as u32) } else { None };
                reader.services.push(Service { name, site, after });
                reader.want(";")?;
            }
            "exit" => {
                let name = reader.new_name()?;
                reader.want("=")?;
                let site = reader.constant()? as u32;
                reader.exits.push((name, site));
                reader.want(";")?;
            }
            "fn" => {
                let name = reader.name()?;
                reader.function(&name, &mut functions)?;
            }
            other => return reader.wrong(format!("{other}: known here are const, record, place, service, exit, fn and the main part in {{ }}")),
        }
    }
    if !main {
        return Err("the main part in { } is missing".to_string());
    }
    let _ = SEGMENTS;
    Ok(Routine { name, place, services: reader.services, exits: reader.exits, functions })
}
