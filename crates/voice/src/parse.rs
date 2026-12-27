use std::collections::HashSet;
use std::rc::Rc;

const SIGNS: [&str; 57] = [
    ">>>=", "...", "<<=", ">>=", ">>>", "===", "!==", "**=", "=>", "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "<<", ">>", "**", "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~", "?", ":", "=", ".", "@", "#", "\\",
];
const DEEPEST: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Two {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    And,
    Or,
    Xor,
    Left,
    Right,
    Wide,
    Alike,
    Unlike,
    Same,
    Other,
    Less,
    Most,
    More,
    Least,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum One {
    Minus,
    Plus,
    Not,
    Flip,
    Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Join {
    And,
    Or,
    Else,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Null,
    Undefined,
    Name(String),
    List(Vec<Expr>),
    Spread(Box<Expr>),
    Object(Vec<(String, Expr)>),
    Function(Rc<Function>),
    One(One, Box<Expr>),
    Step { target: Box<Expr>, by: f64, before: bool },
    Two(Two, Box<Expr>, Box<Expr>),
    Join(Join, Box<Expr>, Box<Expr>),
    Choice(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(Option<Two>, Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    New(String, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Name(String),
    List(Vec<Option<Pattern>>),
    Object(Vec<(String, Pattern)>),
}

#[derive(Clone, Debug)]
pub struct Function {
    pub params: Vec<(Pattern, Option<Expr>)>,
    pub body: Vec<Statement>,
    pub inner: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct Statement {
    pub line: u32,
    pub what: What,
}

#[derive(Clone, Debug)]
pub enum What {
    Let(Vec<(Pattern, Option<Expr>)>),
    Function(String, Rc<Function>),
    Expr(Expr),
    If(Expr, Box<Statement>, Option<Box<Statement>>),
    For(Option<Box<Statement>>, Option<Expr>, Option<Expr>, Box<Statement>),
    Each(Pattern, Expr, Box<Statement>),
    While(Expr, Box<Statement>),
    Until(Box<Statement>, Expr),
    Return(Option<Expr>),
    Break,
    Continue,
    Throw(Expr),
    Try(Vec<Statement>, Option<String>, Vec<Statement>),
    Switch(Expr, Vec<(Option<Expr>, Vec<Statement>)>),
    Block(Vec<Statement>),
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Sign(&'static str),
    End,
}

struct Lexed {
    token: Token,
    line: u32,
    fresh: bool,
}

struct Parser {
    tokens: Vec<Lexed>,
    at: usize,
    used: Vec<HashSet<String>>,
    deep: usize,
}

type Read<T> = Result<T, String>;

fn number(text: &str) -> Option<f64> {
    let digits = text.replace('_', "");
    let whole = |rest: &str, base: u32| u64::from_str_radix(rest, base).ok().map(|value| value as f64);
    match digits.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0x") => whole(&digits[2..], 16),
        Some("0b") => whole(&digits[2..], 2),
        Some("0o") => whole(&digits[2..], 8),
        _ => digits.parse().ok(),
    }
}

fn lex(text: &str) -> Read<Vec<Lexed>> {
    let bytes = text.as_bytes();
    let (mut at, mut line, mut fresh, mut tokens) = (0, 1u32, true, Vec::new());
    while at < bytes.len() {
        let (byte, rest) = (bytes[at], &text[at..]);
        if byte == b'\n' {
            (at, line, fresh) = (at + 1, line + 1, true);
            continue;
        }
        if byte.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").ok_or(format!("line {line}: a remark without an end"))? + 2;
            line += rest[..end].matches('\n').count() as u32;
            at += end;
            continue;
        }
        let starts = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$';
        let token = if byte.is_ascii_digit() || (byte == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)) {
            let hexed = rest.len() > 1 && bytes[at] == b'0' && matches!(bytes[at + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O');
            let mut end = at + if hexed { 2 } else { 0 };
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || (!hexed && (bytes[end] == b'.' || (matches!(bytes[end], b'+' | b'-') && matches!(bytes[end - 1], b'e' | b'E'))))) {
                end += 1;
            }
            let word = &text[at..end];
            at = end;
            Token::Number(number(word).ok_or(format!("line {line}: {word} is no number"))?)
        } else if starts(byte) {
            let end = (at..bytes.len()).find(|&end| !(starts(bytes[end]) || bytes[end].is_ascii_digit())).unwrap_or(bytes.len());
            let word = text[at..end].to_string();
            at = end;
            Token::Name(word)
        } else if byte == b'"' || byte == b'\'' {
            let (mut out, mut letters) = (String::new(), rest[1..].char_indices());
            let end = loop {
                match letters.next() {
                    Some((_, '\n')) | None => return Err(format!("line {line}: a text without an end")),
                    Some((end, letter)) if letter as u32 == byte as u32 => break end,
                    Some((_, '\\')) => out.push(match letters.next().map(|next| next.1) {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('0') => '\0',
                        Some(other) if "\\'\"".contains(other) => other,
                        _ => return Err(format!("line {line}: this sign behind \\ is not known")),
                    }),
                    Some((_, letter)) => out.push(letter),
                }
            };
            at += end + 2;
            Token::Text(out)
        } else {
            let sign = SIGNS.into_iter().find(|sign| rest.starts_with(sign)).ok_or(format!("line {line}: {} is not part of the language", rest.chars().next().unwrap_or(' ')))?;
            at += sign.len();
            Token::Sign(sign)
        };
        tokens.push(Lexed { token, line, fresh });
        fresh = false;
    }
    tokens.push(Lexed { token: Token::End, line, fresh: true });
    Ok(tokens)
}

fn strength(sign: &str) -> Option<(u8, Result<Two, Join>)> {
    Some(match sign {
        "??" => (1, Err(Join::Else)),
        "||" => (2, Err(Join::Or)),
        "&&" => (3, Err(Join::And)),
        "|" => (4, Ok(Two::Or)),
        "^" => (5, Ok(Two::Xor)),
        "&" => (6, Ok(Two::And)),
        "==" => (7, Ok(Two::Alike)),
        "!=" => (7, Ok(Two::Unlike)),
        "===" => (7, Ok(Two::Same)),
        "!==" => (7, Ok(Two::Other)),
        "<" => (8, Ok(Two::Less)),
        "<=" => (8, Ok(Two::Most)),
        ">" => (8, Ok(Two::More)),
        ">=" => (8, Ok(Two::Least)),
        "<<" => (9, Ok(Two::Left)),
        ">>" => (9, Ok(Two::Right)),
        ">>>" => (9, Ok(Two::Wide)),
        "+" => (10, Ok(Two::Add)),
        "-" => (10, Ok(Two::Sub)),
        "*" => (11, Ok(Two::Mul)),
        "/" => (11, Ok(Two::Div)),
        "%" => (11, Ok(Two::Rem)),
        "**" => (12, Ok(Two::Pow)),
        _ => return None,
    })
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.at].token
    }

    fn line(&self) -> u32 {
        self.tokens[self.at].line
    }

    fn odd<T>(&self, what: &str) -> Read<T> {
        Err(format!("line {}: {what}", self.line()))
    }

    fn next(&mut self) -> Token {
        let token = self.token().clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn is(&self, sign: &str) -> bool {
        matches!(self.token(), Token::Sign(found) if *found == sign)
    }

    fn word(&self, name: &str) -> bool {
        matches!(self.token(), Token::Name(found) if found == name)
    }

    fn take(&mut self, sign: &str) -> bool {
        let there = self.is(sign);
        self.at += there as usize;
        there
    }

    fn take_word(&mut self, name: &str) -> bool {
        let there = self.word(name);
        self.at += there as usize;
        there
    }

    fn need(&mut self, sign: &str) -> Read<()> {
        if self.take(sign) { Ok(()) } else { self.odd(&format!("{sign} is missing, there is {:?}", self.token())) }
    }

    fn name(&mut self) -> Read<String> {
        match self.next() {
            Token::Name(name) => Ok(name),
            other => self.odd(&format!("a name is missing, there is {other:?}")),
        }
    }

    fn ends(&mut self) -> Read<()> {
        if self.take(";") || self.is("}") || *self.token() == Token::End || self.tokens[self.at].fresh {
            return Ok(());
        }
        self.odd(&format!("the statement does not end here, there is {:?}", self.token()))
    }

    fn use_name(&mut self, name: &str) {
        let inside = self.used.len().saturating_sub(1);
        for outer in &mut self.used[..inside] {
            outer.insert(name.to_string());
        }
    }

    fn pattern(&mut self) -> Read<Pattern> {
        if self.take("[") {
            let mut parts = Vec::new();
            while !self.take("]") {
                if self.take(",") {
                    parts.push(None);
                    continue;
                }
                parts.push(Some(self.pattern()?));
                if !self.is("]") {
                    self.need(",")?;
                }
            }
            return Ok(Pattern::List(parts));
        }
        if self.take("{") {
            let mut parts = Vec::new();
            while !self.take("}") {
                let name = self.name()?;
                let to = if self.take(":") { self.pattern()? } else { Pattern::Name(name.clone()) };
                parts.push((name, to));
                if !self.is("}") {
                    self.need(",")?;
                }
            }
            return Ok(Pattern::Object(parts));
        }
        Ok(Pattern::Name(self.name()?))
    }

    fn params(&mut self) -> Read<Vec<(Pattern, Option<Expr>)>> {
        let mut params = Vec::new();
        self.need("(")?;
        while !self.take(")") {
            let pattern = self.pattern()?;
            let usual = if self.take("=") { Some(self.assignment()?) } else { None };
            params.push((pattern, usual));
            if !self.is(")") {
                self.need(",")?;
            }
        }
        Ok(params)
    }

    fn function(&mut self, arrow: bool) -> Read<Rc<Function>> {
        self.used.push(HashSet::new());
        let params = if arrow && !self.is("(") { vec![(Pattern::Name(self.name()?), None)] } else { self.params()? };
        if arrow {
            self.need("=>")?;
        }
        let body = if arrow && !self.is("{") {
            let line = self.line();
            vec![Statement { line, what: What::Return(Some(self.assignment()?)) }]
        } else {
            self.block()?
        };
        let inner = self.used.pop().unwrap_or_default();
        Ok(Rc::new(Function { params, body, inner }))
    }

    fn is_arrow(&self) -> bool {
        let sign = |at: usize, sign: &str| matches!(self.tokens.get(at).map(|one| &one.token), Some(Token::Sign(found)) if *found == sign);
        if matches!(self.token(), Token::Name(_)) {
            return sign(self.at + 1, "=>");
        }
        if !self.is("(") {
            return false;
        }
        let mut deep = 0;
        for at in self.at..self.tokens.len() {
            if sign(at, "(") {
                deep += 1;
            } else if sign(at, ")") {
                deep -= 1;
                if deep == 0 {
                    return sign(at + 1, "=>");
                }
            }
        }
        false
    }

    fn arguments(&mut self) -> Read<Vec<Expr>> {
        let mut all = Vec::new();
        while !self.take(")") {
            all.push(self.item()?);
            if !self.is(")") {
                self.need(",")?;
            }
        }
        Ok(all)
    }

    fn item(&mut self) -> Read<Expr> {
        if self.take("...") { Ok(Expr::Spread(Box::new(self.assignment()?))) } else { self.assignment() }
    }

    fn object(&mut self) -> Read<Expr> {
        let mut fields = Vec::new();
        while !self.take("}") {
            let name = match self.next() {
                Token::Name(name) | Token::Text(name) => name,
                Token::Number(number) => format!("{number}"),
                other => return self.odd(&format!("a field's name is missing, there is {other:?}")),
            };
            let value = if self.take(":") {
                self.assignment()?
            } else {
                self.use_name(&name);
                Expr::Name(name.clone())
            };
            fields.push((name, value));
            if !self.is("}") {
                self.need(",")?;
            }
        }
        Ok(Expr::Object(fields))
    }

    fn primary(&mut self) -> Read<Expr> {
        if self.is_arrow() {
            return Ok(Expr::Function(self.function(true)?));
        }
        Ok(match self.next() {
            Token::Number(number) => Expr::Number(number),
            Token::Text(text) => Expr::Text(text),
            Token::Sign("(") => {
                let inside = self.expression()?;
                self.need(")")?;
                inside
            }
            Token::Sign("[") => {
                let mut items = Vec::new();
                while !self.take("]") {
                    items.push(self.item()?);
                    if !self.is("]") {
                        self.need(",")?;
                    }
                }
                Expr::List(items)
            }
            Token::Sign("{") => self.object()?,
            Token::Name(name) => match name.as_str() {
                "true" => Expr::Bool(true),
                "false" => Expr::Bool(false),
                "null" => Expr::Null,
                "undefined" => Expr::Undefined,
                "function" => {
                    if matches!(self.token(), Token::Name(_)) {
                        self.next();
                    }
                    Expr::Function(self.function(false)?)
                }
                "new" => {
                    let name = self.name()?;
                    let given = if self.take("(") { self.arguments()? } else { Vec::new() };
                    Expr::New(name, given)
                }
                "this" | "class" | "async" | "await" | "yield" | "delete" | "void" | "import" | "eval" => return self.odd(&format!("{name} is not part of the language")),
                _ => {
                    self.use_name(&name);
                    Expr::Name(name)
                }
            },
            other => return self.odd(&format!("a value is missing, there is {other:?}")),
        })
    }

    fn postfix(&mut self) -> Read<Expr> {
        let mut expr = self.primary()?;
        loop {
            if self.take(".") {
                expr = Expr::Member(Box::new(expr), self.name()?);
            } else if self.take("[") {
                let index = self.expression()?;
                self.need("]")?;
                expr = Expr::Index(Box::new(expr), Box::new(index));
            } else if self.take("(") {
                expr = Expr::Call(Box::new(expr), self.arguments()?);
            } else if (self.is("++") || self.is("--")) && !self.tokens[self.at].fresh {
                let by = if self.next() == Token::Sign("++") { 1.0 } else { -1.0 };
                self.settable(&expr)?;
                expr = Expr::Step { target: Box::new(expr), by, before: false };
            } else {
                return Ok(expr);
            }
        }
    }

    fn settable(&self, expr: &Expr) -> Read<()> {
        match expr {
            Expr::Name(_) | Expr::Member(..) | Expr::Index(..) => Ok(()),
            _ => self.odd("this cannot be set"),
        }
    }

    fn unary(&mut self) -> Read<Expr> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return self.odd("this is nested too deeply");
        }
        let made = self.unary_inside();
        self.deep -= 1;
        made
    }

    fn unary_inside(&mut self) -> Read<Expr> {
        for (sign, one) in [("-", One::Minus), ("+", One::Plus), ("!", One::Not), ("~", One::Flip)] {
            if self.take(sign) {
                return Ok(match (one, self.unary()?) {
                    (One::Minus, Expr::Number(number)) => Expr::Number(-number),
                    (_, of) => Expr::One(one, Box::new(of)),
                });
            }
        }
        if self.take_word("typeof") {
            return Ok(Expr::One(One::Kind, Box::new(self.unary()?)));
        }
        for (sign, by) in [("++", 1.0), ("--", -1.0)] {
            if self.take(sign) {
                let target = self.unary()?;
                self.settable(&target)?;
                return Ok(Expr::Step { target: Box::new(target), by, before: true });
            }
        }
        self.postfix()
    }

    fn binary(&mut self, least: u8) -> Read<Expr> {
        let mut left = self.unary()?;
        while let Token::Sign(sign) = *self.token() {
            let Some((strong, what)) = strength(sign).filter(|found| found.0 >= least) else { break };
            self.next();
            let right = self.binary(if what == Ok(Two::Pow) { strong } else { strong + 1 })?;
            left = match what {
                Ok(two) => Expr::Two(two, Box::new(left), Box::new(right)),
                Err(join) => Expr::Join(join, Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }

    fn assignment(&mut self) -> Read<Expr> {
        let left = self.binary(1)?;
        if self.take("?") {
            let yes = self.assignment()?;
            self.need(":")?;
            return Ok(Expr::Choice(Box::new(left), Box::new(yes), Box::new(self.assignment()?)));
        }
        let Token::Sign(sign) = *self.token() else { return Ok(left) };
        let two = match sign {
            "=" => None,
            _ => match sign.strip_suffix('=').and_then(strength) {
                Some((_, Ok(two))) if !matches!(two, Two::Less | Two::More | Two::Alike | Two::Unlike) => Some(two),
                _ => return Ok(left),
            },
        };
        self.settable(&left)?;
        self.next();
        Ok(Expr::Assign(two, Box::new(left), Box::new(self.assignment()?)))
    }

    fn expression(&mut self) -> Read<Expr> {
        let expr = self.assignment()?;
        if self.is(",") {
            return self.odd("two expressions with a comma between them are not part of the language");
        }
        Ok(expr)
    }

    fn block(&mut self) -> Read<Vec<Statement>> {
        self.need("{")?;
        let mut all = Vec::new();
        while !self.take("}") {
            if self.take(";") {
                continue;
            }
            all.push(self.statement()?);
        }
        Ok(all)
    }

    fn declared(&mut self) -> Read<What> {
        let mut all = Vec::new();
        loop {
            let pattern = self.pattern()?;
            let value = if self.take("=") { Some(self.assignment()?) } else { None };
            all.push((pattern, value));
            if !self.take(",") {
                return Ok(What::Let(all));
            }
        }
    }

    fn heads(&mut self) -> Read<Expr> {
        self.need("(")?;
        let head = self.expression()?;
        self.need(")")?;
        Ok(head)
    }

    fn body(&mut self) -> Read<Box<Statement>> {
        if self.is(";") {
            let line = self.line();
            self.next();
            return Ok(Box::new(Statement { line, what: What::Block(Vec::new()) }));
        }
        Ok(Box::new(self.statement()?))
    }

    fn round(&mut self) -> Read<What> {
        self.need("(")?;
        let line = self.line();
        let mut first = None;
        if !self.take(";") {
            if self.take_word("let") || self.take_word("const") || self.take_word("var") {
                let before = self.at;
                let pattern = self.pattern()?;
                if self.take_word("of") {
                    let over = self.assignment()?;
                    self.need(")")?;
                    return Ok(What::Each(pattern, over, self.body()?));
                }
                self.at = before;
                first = Some(Box::new(Statement { line, what: self.declared()? }));
            } else {
                first = Some(Box::new(Statement { line, what: What::Expr(self.expression()?) }));
            }
            self.need(";")?;
        }
        let test = if self.is(";") { None } else { Some(self.expression()?) };
        self.need(";")?;
        let step = if self.is(")") { None } else { Some(self.expression()?) };
        self.need(")")?;
        Ok(What::For(first, test, step, self.body()?))
    }

    fn cases(&mut self) -> Read<What> {
        let of = self.heads()?;
        self.need("{")?;
        let mut cases = Vec::new();
        while !self.take("}") {
            let test = if self.take_word("default") {
                None
            } else if self.take_word("case") {
                Some(self.expression()?)
            } else {
                return self.odd("case or default is missing");
            };
            self.need(":")?;
            let mut all = Vec::new();
            while !self.word("case") && !self.word("default") && !self.is("}") {
                all.push(self.statement()?);
            }
            cases.push((test, all));
        }
        Ok(What::Switch(of, cases))
    }

    fn statement(&mut self) -> Read<Statement> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return self.odd("this is nested too deeply");
        }
        let line = self.line();
        let what = self.statement_inside()?;
        self.deep -= 1;
        Ok(Statement { line, what })
    }

    fn statement_inside(&mut self) -> Read<What> {
        if self.is("{") {
            return Ok(What::Block(self.block()?));
        }
        let Token::Name(word) = self.token().clone() else {
            let expr = self.expression()?;
            self.ends()?;
            return Ok(What::Expr(expr));
        };
        let what = match word.as_str() {
            "let" | "const" | "var" => {
                self.next();
                self.declared()?
            }
            "function" => {
                self.next();
                let name = self.name()?;
                return Ok(What::Function(name, self.function(false)?));
            }
            "if" => {
                self.next();
                let test = self.heads()?;
                let yes = self.body()?;
                let no = if self.take_word("else") { Some(self.body()?) } else { None };
                return Ok(What::If(test, yes, no));
            }
            "for" => {
                self.next();
                return self.round();
            }
            "while" => {
                self.next();
                let test = self.heads()?;
                return Ok(What::While(test, self.body()?));
            }
            "do" => {
                self.next();
                let body = self.body()?;
                if !self.take_word("while") {
                    return self.odd("while is missing behind do");
                }
                let test = self.heads()?;
                self.take(";");
                return Ok(What::Until(body, test));
            }
            "switch" => {
                self.next();
                return self.cases();
            }
            "try" => {
                self.next();
                let tried = self.block()?;
                if !self.take_word("catch") {
                    return self.odd("catch is missing behind try");
                }
                let name = if self.take("(") {
                    let name = self.name()?;
                    self.need(")")?;
                    Some(name)
                } else {
                    None
                };
                let caught = self.block()?;
                if self.word("finally") {
                    return self.odd("finally is not part of the language");
                }
                return Ok(What::Try(tried, name, caught));
            }
            "return" => {
                self.next();
                let bare = self.is(";") || self.is("}") || self.tokens[self.at].fresh;
                What::Return(if bare { None } else { Some(self.expression()?) })
            }
            "break" | "continue" => {
                self.next();
                if matches!(self.token(), Token::Name(_)) && !self.tokens[self.at].fresh {
                    return self.odd("a loop with a name is not part of the language");
                }
                if word == "break" { What::Break } else { What::Continue }
            }
            "throw" => {
                self.next();
                What::Throw(self.expression()?)
            }
            _ => What::Expr(self.expression()?),
        };
        self.ends()?;
        Ok(what)
    }
}

pub fn parse(text: &str) -> Result<Vec<Statement>, String> {
    let mut parser = Parser { tokens: lex(text)?, at: 0, used: vec![HashSet::new()], deep: 0 };
    let mut all = Vec::new();
    while *parser.token() != Token::End {
        if !parser.take(";") {
            all.push(parser.statement()?);
        }
    }
    Ok(all)
}
