use session::{Place, Register};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Same,
    Other,
    Less,
    AtMost,
    More,
    AtLeast,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Own {
    Signed,
    Signed8,
    Low,
    High,
    Word,
    Byte,
    Min,
    Max,
    Abs,
    Compare,
    Compare8,
    Added,
    Added8,
    Tested,
    Tested8,
    Copy,
    Fill,
    FillWords,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Memory {
    pub bytes: u8,
    pub signed: bool,
    pub segment: Expr,
    pub offset: Expr,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Expr {
    Number(i64),
    Local(usize),
    Register(Register),
    Flag(u32),
    Memory(Box<Memory>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Flip(Box<Expr>),
    Two(Op, Box<Expr>, Box<Expr>),
    Both(Box<Expr>, Box<Expr>),
    Either(Box<Expr>, Box<Expr>),
    Call(usize, Vec<Expr>),
    Own(Own, Vec<Expr>),
    Pop,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Target {
    Local(usize),
    Register(Register),
    Flag(u32),
    Memory(Box<Memory>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Arm {
    pub values: Vec<(i64, i64)>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Set(Target, Expr),
    Update(Target, Op, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Loop(Vec<Stmt>),
    For { slot: usize, from: Expr, to: Expr, last: bool, body: Vec<Stmt> },
    Match { slot: usize, on: Expr, arms: Vec<Arm> },
    Break,
    Continue,
    Return(Option<Expr>),
    Leave(usize),
    Service(usize),
    Push(Expr),
    Do(Expr),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Stmt {
    pub line: usize,
    pub what: What,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Function {
    pub name: String,
    pub takes: usize,
    pub slots: usize,
    pub body: Vec<Stmt>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Service {
    pub name: String,
    pub site: u32,
    pub after: Option<u32>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Routine {
    pub name: String,
    pub place: Place,
    pub services: Vec<Service>,
    pub exits: Vec<(String, u32)>,
    pub functions: Vec<Function>,
}

pub enum Node<'a> {
    Expr(&'a mut Expr, usize),
    Stmt(&'a mut Stmt),
    Body(&'a mut Vec<Stmt>),
}

type See<'s> = &'s mut dyn FnMut(Node);

fn memory(it: &mut Memory, line: usize, see: See) {
    expr(&mut it.segment, line, see);
    expr(&mut it.offset, line, see);
}

fn expr(it: &mut Expr, line: usize, see: See) {
    see(Node::Expr(it, line));
    match it {
        Expr::Memory(place) => memory(place, line, see),
        Expr::Not(a) | Expr::Minus(a) | Expr::Flip(a) => expr(a, line, see),
        Expr::Two(_, a, b) | Expr::Both(a, b) | Expr::Either(a, b) => {
            expr(a, line, see);
            expr(b, line, see);
        }
        Expr::Call(_, all) | Expr::Own(_, all) => all.iter_mut().for_each(|one| expr(one, line, see)),
        _ => {}
    }
}

fn target(it: &mut Target, line: usize, see: See) {
    if let Target::Memory(place) = it {
        memory(place, line, see);
    }
}

fn body(all: &mut Vec<Stmt>, see: See) {
    see(Node::Body(all));
    all.iter_mut().for_each(|one| stmt(one, see));
}

fn stmt(it: &mut Stmt, see: See) {
    see(Node::Stmt(it));
    let line = it.line;
    match &mut it.what {
        What::Set(to, value) | What::Update(to, _, value) => {
            target(to, line, see);
            expr(value, line, see);
        }
        What::If(on, yes, no) => {
            expr(on, line, see);
            body(yes, see);
            body(no, see);
        }
        What::While(on, inside) => {
            expr(on, line, see);
            body(inside, see);
        }
        What::Loop(inside) => body(inside, see),
        What::For { from, to, body: inside, .. } => {
            expr(from, line, see);
            expr(to, line, see);
            body(inside, see);
        }
        What::Match { on, arms, .. } => {
            expr(on, line, see);
            arms.iter_mut().for_each(|arm| body(&mut arm.body, see));
        }
        What::Return(Some(value)) | What::Push(value) | What::Do(value) => expr(value, line, see),
        _ => {}
    }
}

impl Routine {
    pub fn walk(&mut self, see: See) {
        self.functions.iter_mut().for_each(|function| body(&mut function.body, see));
    }
}
