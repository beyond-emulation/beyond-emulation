use iced_x86::{Code as Form, Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

pub const MEMORY: u8 = 32;
pub const NUMBER: u8 = 33;
pub const NONE: u8 = 255;
pub const BYTES: u8 = 8;
pub const SEGMENTS: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    Add,
    Adc,
    Sub,
    Sbb,
    Cmp,
    And,
    Or,
    Xor,
    Test,
    Not,
    Neg,
    Inc,
    Dec,
    Mov,
    Xchg,
    Lea,
    LoadFar(u8),
    Push,
    Pop,
    PushAll,
    PopAll,
    PushFlags,
    PopFlags,
    Mul,
    Imul,
    ImulTo,
    Div,
    Idiv,
    Shl,
    Shr,
    Sar,
    Rol,
    Ror,
    Rcl,
    Rcr,
    Cbw,
    Cwd,
    Cwde,
    Cdq,
    Movzx,
    Movsx,
    Xlat,
    Jump,
    JumpBy,
    JumpFar,
    JumpFarBy,
    Call,
    CallBy,
    CallFar,
    CallFarBy,
    Ret,
    RetFar,
    Back,
    When(u8),
    Loop(u8),
    Movs,
    Stos,
    Lods,
    Scas,
    Cmps,
    Clc,
    Stc,
    Cmc,
    Cld,
    Std,
    Cli,
    Sti,
    Sahf,
    Lahf,
    Nop,
}

#[derive(Clone, Copy, Debug)]
pub struct Op {
    pub does: Do,
    pub wide: u8,
    pub len: u8,
    pub again: u8,
    pub to: u8,
    pub from: u8,
    pub segment: u8,
    pub base: u8,
    pub index: u8,
    pub away: u16,
    pub number: u32,
    pub far: u16,
}

pub fn segment(register: Register) -> Option<u8> {
    Some(match register {
        Register::ES => 0,
        Register::CS => 1,
        Register::SS => 2,
        Register::DS => 3,
        Register::FS => 4,
        Register::GS => 5,
        _ => return None,
    })
}

fn register(register: Register) -> Option<u8> {
    if let Some(at) = segment(register) {
        return Some(SEGMENTS + at);
    }
    let number = register.number() as u8;
    match register.size() {
        1 if number < 8 => Some(BYTES + number),
        2 | 4 if number < 8 => Some(number),
        _ => None,
    }
}

fn condition(form: Mnemonic) -> Option<u8> {
    Some(match form {
        Mnemonic::Jo => 0,
        Mnemonic::Jno => 1,
        Mnemonic::Jb => 2,
        Mnemonic::Jae => 3,
        Mnemonic::Je => 4,
        Mnemonic::Jne => 5,
        Mnemonic::Jbe => 6,
        Mnemonic::Ja => 7,
        Mnemonic::Js => 8,
        Mnemonic::Jns => 9,
        Mnemonic::Jp => 10,
        Mnemonic::Jnp => 11,
        Mnemonic::Jl => 12,
        Mnemonic::Jge => 13,
        Mnemonic::Jle => 14,
        Mnemonic::Jg => 15,
        _ => return None,
    })
}

fn wide(kind: OpKind, one: &Instruction, which: u32) -> u8 {
    match kind {
        OpKind::Register => one.op_register(which).size() as u8,
        OpKind::Memory => one.memory_size().size() as u8,
        OpKind::Immediate8 => 1,
        OpKind::Immediate32 => 4,
        _ => 2,
    }
}

fn verb(one: &Instruction) -> Option<(Do, u8)> {
    use Do::*;
    let first = if one.op_count() > 0 { wide(one.op0_kind(), one, 0) } else { 2 };
    let plain = |does| Some((does, first));
    match one.mnemonic() {
        Mnemonic::Add => plain(Add),
        Mnemonic::Adc => plain(Adc),
        Mnemonic::Sub => plain(Sub),
        Mnemonic::Sbb => plain(Sbb),
        Mnemonic::Cmp => plain(Cmp),
        Mnemonic::And => plain(And),
        Mnemonic::Or => plain(Or),
        Mnemonic::Xor => plain(Xor),
        Mnemonic::Test => plain(Test),
        Mnemonic::Not => plain(Not),
        Mnemonic::Neg => plain(Neg),
        Mnemonic::Inc => plain(Inc),
        Mnemonic::Dec => plain(Dec),
        Mnemonic::Mov => plain(Mov),
        Mnemonic::Xchg => plain(Xchg),
        Mnemonic::Lea => plain(Lea),
        Mnemonic::Les => Some((LoadFar(0), 2)),
        Mnemonic::Lss => Some((LoadFar(2), 2)),
        Mnemonic::Lds => Some((LoadFar(3), 2)),
        Mnemonic::Lfs => Some((LoadFar(4), 2)),
        Mnemonic::Lgs => Some((LoadFar(5), 2)),
        Mnemonic::Push => Some((Push, if one.op0_kind() == OpKind::Immediate8to16 { 2 } else { first })),
        Mnemonic::Pop => plain(Pop),
        Mnemonic::Pusha => Some((PushAll, 2)),
        Mnemonic::Popa => Some((PopAll, 2)),
        Mnemonic::Pushf => Some((PushFlags, 2)),
        Mnemonic::Popf => Some((PopFlags, 2)),
        Mnemonic::Mul => plain(Mul),
        Mnemonic::Imul if one.op_count() == 1 => plain(Imul),
        Mnemonic::Imul => plain(ImulTo),
        Mnemonic::Div => plain(Div),
        Mnemonic::Idiv => plain(Idiv),
        Mnemonic::Shl | Mnemonic::Sal => plain(Shl),
        Mnemonic::Shr => plain(Shr),
        Mnemonic::Sar => plain(Sar),
        Mnemonic::Rol => plain(Rol),
        Mnemonic::Ror => plain(Ror),
        Mnemonic::Rcl => plain(Rcl),
        Mnemonic::Rcr => plain(Rcr),
        Mnemonic::Cbw => Some((Cbw, 2)),
        Mnemonic::Cwd => Some((Cwd, 2)),
        Mnemonic::Cwde => Some((Cwde, 4)),
        Mnemonic::Cdq => Some((Cdq, 4)),
        Mnemonic::Movzx => plain(Movzx),
        Mnemonic::Movsx => plain(Movsx),
        Mnemonic::Xlatb => Some((Xlat, 1)),
        Mnemonic::Jmp => match one.op0_kind() {
            OpKind::NearBranch16 => Some((Jump, 2)),
            OpKind::FarBranch16 => Some((JumpFar, 2)),
            OpKind::Register => Some((JumpBy, 2)),
            OpKind::Memory if one.code() == Form::Jmp_m1616 => Some((JumpFarBy, 2)),
            OpKind::Memory if one.code() == Form::Jmp_rm16 => Some((JumpBy, 2)),
            _ => None,
        },
        Mnemonic::Call => match one.op0_kind() {
            OpKind::NearBranch16 => Some((Call, 2)),
            OpKind::FarBranch16 => Some((CallFar, 2)),
            OpKind::Register => Some((CallBy, 2)),
            OpKind::Memory if one.code() == Form::Call_m1616 => Some((CallFarBy, 2)),
            OpKind::Memory if one.code() == Form::Call_rm16 => Some((CallBy, 2)),
            _ => None,
        },
        Mnemonic::Ret => Some((Ret, 2)),
        Mnemonic::Retf => Some((RetFar, 2)),
        Mnemonic::Iret => Some((Back, 2)),
        Mnemonic::Loop => Some((Loop(0), 2)),
        Mnemonic::Loope => Some((Loop(1), 2)),
        Mnemonic::Loopne => Some((Loop(2), 2)),
        Mnemonic::Jcxz => Some((Loop(3), 2)),
        Mnemonic::Movsb => Some((Movs, 1)),
        Mnemonic::Movsw => Some((Movs, 2)),
        Mnemonic::Movsd => Some((Movs, 4)),
        Mnemonic::Stosb => Some((Stos, 1)),
        Mnemonic::Stosw => Some((Stos, 2)),
        Mnemonic::Stosd => Some((Stos, 4)),
        Mnemonic::Lodsb => Some((Lods, 1)),
        Mnemonic::Lodsw => Some((Lods, 2)),
        Mnemonic::Lodsd => Some((Lods, 4)),
        Mnemonic::Scasb => Some((Scas, 1)),
        Mnemonic::Scasw => Some((Scas, 2)),
        Mnemonic::Scasd => Some((Scas, 4)),
        Mnemonic::Cmpsb => Some((Cmps, 1)),
        Mnemonic::Cmpsw => Some((Cmps, 2)),
        Mnemonic::Cmpsd => Some((Cmps, 4)),
        Mnemonic::Clc => Some((Clc, 2)),
        Mnemonic::Stc => Some((Stc, 2)),
        Mnemonic::Cmc => Some((Cmc, 2)),
        Mnemonic::Cld => Some((Cld, 2)),
        Mnemonic::Std => Some((Std, 2)),
        Mnemonic::Cli => Some((Cli, 2)),
        Mnemonic::Sti => Some((Sti, 2)),
        Mnemonic::Sahf => Some((Sahf, 2)),
        Mnemonic::Lahf => Some((Lahf, 2)),
        Mnemonic::Nop => Some((Nop, 2)),
        other => condition(other).map(|which| (When(which), 2)),
    }
}

pub fn read(bytes: &[u8], ip: u16) -> Option<Op> {
    let one = Decoder::with_ip(16, bytes, ip as u64, DecoderOptions::NONE).decode();
    if one.is_invalid() || one.has_lock_prefix() && one.op0_kind() != OpKind::Memory {
        return None;
    }
    let (does, wide) = verb(&one)?;
    let mut op = Op { does, wide, len: one.len() as u8, again: 0, to: NONE, from: NONE, segment: 3, base: NONE, index: NONE, away: 0, number: 0, far: 0 };
    op.again = if one.has_repne_prefix() { 2 } else { one.has_rep_prefix() as u8 };
    let text = matches!(does, Do::Movs | Do::Stos | Do::Lods | Do::Scas | Do::Cmps | Do::Xlat);
    if text {
        op.segment = if one.has_segment_prefix() { segment(one.segment_prefix())? } else { 3 };
        return Some(op);
    }
    if !matches!(does, Do::Movs | Do::Stos | Do::Lods | Do::Scas | Do::Cmps) {
        op.again = 0;
    }
    for which in 0..one.op_count().min(3) {
        let code = match one.op_kind(which) {
            OpKind::Register => register(one.op_register(which))?,
            OpKind::Memory => {
                let known = |r: Register| if r == Register::None { Some(NONE) } else { Some(r.number() as u8).filter(|_| r.size() == 2) };
                op.segment = segment(one.memory_segment())?;
                op.base = known(one.memory_base())?;
                op.index = known(one.memory_index())?;
                op.away = one.memory_displacement32() as u16;
                MEMORY
            }
            OpKind::NearBranch16 => {
                op.number = one.near_branch16() as u32;
                NUMBER
            }
            OpKind::FarBranch16 => {
                op.number = one.far_branch16() as u32;
                op.far = one.far_branch_selector();
                NUMBER
            }
            OpKind::Immediate8 | OpKind::Immediate16 | OpKind::Immediate32 | OpKind::Immediate8to16 | OpKind::Immediate8to32 => {
                op.number = one.immediate(which) as u32;
                NUMBER
            }
            _ => return None,
        };
        match which {
            0 => op.to = code,
            1 => op.from = code,
            _ => op.again = 1,
        }
    }
    if matches!(does, Do::Movzx | Do::Movsx) {
        op.far = self::wide(one.op1_kind(), &one, 1) as u16;
    }
    Some(op)
}
