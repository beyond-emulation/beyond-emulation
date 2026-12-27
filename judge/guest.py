import struct
import sys
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent

LEAD_TICKS = 18
KEY_BYTES = 8192
LOG_BYTES = 28672
END = 0xFFFE

LAYOUT = [
    ('OLD', 4), ('TICKS', 2), ('WAIT', 2), ('POS', 2), ('LOGPOS', 2), ('SDAOFS', 2), ('SDASEG', 2), ('OWNPSP', 2),
    ('BUSY', 2), ('GAMEPSP', 2), ('SPSAVE', 2), ('UNTIL', 2), ('PICMASK', 2), ('START', 2), ('EXECERR', 2),
    ('PARAM', 14), ('TAIL', 8), ('FCB', 32), ('NKEYS', 12), ('NGAME', 12), ('NLOG', 12), ('NMEM', 12), ('DAC', 768),
    ('KEYS', KEY_BYTES), ('LOG', LOG_BYTES), ('STACKB', 1024), ('STACK', 1024), ('TOP', 0),
]


def source(base, polls):
    at, where = base, {}
    extra = [('KEYV', 4), ('MOUSEV', 4), ('DOSV', 4), ('PASSES', 2)] if polls else []
    for name, size in extra + LAYOUT:
        where[name] = at
        at += size
    a = {name: '0x%x' % value for name, value in where.items()}
    a['LOGEND'] = '0x%x' % (where['LOG'] + LOG_BYTES)
    a['PARAS'] = '0x%x' % ((where['TOP'] + 15) // 16 + 1)
    a['SDAOFS2'] = a['SDASEG']
    a['TICKHI'] = '0x%x' % (where['TICKS'] + 1)
    a['OLD2'] = '0x%x' % (where['OLD'] + 2)
    a['PARAM2'] = '0x%x' % (where['PARAM'] + 2)
    a['PARAM4'] = '0x%x' % (where['PARAM'] + 4)
    a['PARAM6'] = '0x%x' % (where['PARAM'] + 6)
    a['PARAM8'] = '0x%x' % (where['PARAM'] + 8)
    a['PARAMA'] = '0x%x' % (where['PARAM'] + 10)
    a['PARAMC'] = '0x%x' % (where['PARAM'] + 12)
    a['FCB2'] = '0x%x' % (where['FCB'] + 16)
    a['TAIL'] = a['DAC']
    a['NGAME'] = '0x%x' % (where['DAC'] + 128)
    a['LEAD'] = '0x%x' % LEAD_TICKS
    a['KEYMAX'] = '0x%x' % KEY_BYTES
    a['LOGLEN'] = '0x%x' % LOG_BYTES
    a['LOGWORDS'] = '0x%x' % (LOG_BYTES // 2)
    a['SLEEP'] = 'hlt' if polls else ''
    a['INSTALL'] = """
    cli
    mov eax, es:[0x58]
    mov [{KEYV}], eax
    mov ax, poll_keys
    mov es:[0x58], ax
    mov es:[0x5a], cs
    mov eax, es:[0xcc]
    mov [{MOUSEV}], eax
    mov ax, poll_mouse
    mov es:[0xcc], ax
    mov es:[0xce], cs
    mov eax, es:[0x84]
    mov [{DOSV}], eax
    mov ax, poll_dos
    mov es:[0x84], ax
    mov es:[0x86], cs
    sti
    """.format(**a) if polls else ''
    a['REMOVE'] = """
    mov eax, [{KEYV}]
    mov es:[0x58], eax
    mov eax, [{MOUSEV}]
    mov es:[0xcc], eax
    mov eax, [{DOSV}]
    mov es:[0x84], eax
    """.format(**a) if polls else ''
    a['HOOKS'] = """
poll_keys:
    pushf
    cmp ah, 1
    je key_pass
    cmp ah, 0x11
    jne key_go
key_pass:
    inc word ptr cs:[{PASSES}]
key_go:
    popf
    .byte 0x2e, 0xff, 0x2e
    .word {KEYV}
poll_mouse:
    pushf
    cmp ax, 3
    je mouse_pass
    cmp ax, 5
    jne mouse_go
mouse_pass:
    inc word ptr cs:[{PASSES}]
mouse_go:
    popf
    .byte 0x2e, 0xff, 0x2e
    .word {MOUSEV}
poll_dos:
    pushf
    cmp ah, 0x0b
    je dos_pass
    cmp ah, 6
    jne dos_go
    cmp dl, 0xff
    jne dos_go
dos_pass:
    inc word ptr cs:[{PASSES}]
dos_go:
    popf
    .byte 0x2e, 0xff, 0x2e
    .word {DOSV}
    """.format(**a) if polls else ''
    a['COUNT'] = "mov ax, [{PASSES}]".format(**a) if polls else "mov ax, es:[0xabba]"
    a['FROM'] = '0x10' if polls else '0xabbb'
    text = '''
    cld
    mov sp, {TOP}
    xor al, al
    out 0x43, al
    in al, 0x40
    mov ah, al
    in al, 0x40
    xchg al, ah
    mov [{START}], ax
    mov bx, {PARAS}
    mov ah, 0x4a
    int 0x21
    mov [{OWNPSP}], cs
    mov di, {LOG}
    mov cx, {LOGWORDS}
    xor ax, ax
    rep stosw
    mov ax, 0x3d00
    mov dx, {NKEYS}
    int 0x21
    jnc opened
    mov ax, 0x4c01
    int 0x21
opened:
    mov bx, ax
    mov ah, 0x3f
    mov cx, {KEYMAX}
    mov dx, {KEYS}
    int 0x21
    mov ah, 0x3e
    int 0x21
    mov ax, [{KEYS}]
    mov [{WAIT}], ax
    push ds
    mov ax, 0x5d06
    int 0x21
    mov ax, ds
    pop ds
    mov [{SDASEG}], ax
    mov [{SDAOFS}], si
    mov ah, 0x2b
    mov cx, 1990
    mov dx, 0x0601
    int 0x21
    mov ah, 0x2d
    mov cx, 0x0c00
    xor dx, dx
    int 0x21
    mov ax, 0x13
    int 0x10
    mov ax, 0x40
    mov es, ax
    mov cx, 12
settle:
    mov ax, es:[0x6c]
same:
    {SLEEP}
    cmp ax, es:[0x6c]
    je same
    loop settle
    cli
    xor ax, ax
    mov es, ax
    mov ax, es:[0x20]
    mov [{OLD}], ax
    mov ax, es:[0x22]
    mov [{OLD2}], ax
    mov ax, isr
    mov es:[0x20], ax
    mov es:[0x22], cs
    mov al, 0xb6
    out 0x43, al
    mov al, 0xa9
    out 0x42, al
    mov al, 0x04
    out 0x42, al
    mov dx, 0x3da
inside:
    in al, dx
    test al, 8
    jnz inside
outside:
    in al, dx
    test al, 8
    jz outside
    mov al, 0x36
    out 0x43, al
    xor al, al
    out 0x40, al
    out 0x40, al
    in al, 0x61
    or al, 3
    out 0x61, al
    mov word ptr [{TICKS}], 0
    sti
first:
    cmp word ptr [{TICKS}], 1
    jb first
    in al, 0x61
    and al, 0xfc
    out 0x61, al
    {INSTALL}
lead:
    cmp word ptr [{TICKS}], {LEAD}
    jb lead
    push cs
    pop es
    mov word ptr [{PARAM}], 0
    mov ax, {TAIL}
    mov [{PARAM2}], ax
    mov [{PARAM4}], cs
    mov ax, {FCB}
    mov [{PARAM6}], ax
    mov [{PARAM8}], cs
    mov ax, {FCB2}
    mov [{PARAMA}], ax
    mov [{PARAMC}], cs
    mov [{SPSAVE}], sp
    mov bx, {PARAM}
    mov dx, {NGAME}
    mov ax, 0x4b00
    int 0x21
    mov bx, cs
    cli
    mov ss, bx
    mov sp, {TOP}
    mov ds, bx
    mov es, bx
    mov byte ptr [{BUSY}], 1
    jnc ran
    mov [{EXECERR}], ax
ran:
    xor ax, ax
    mov es, ax
    {REMOVE}
    mov ax, [{OLD}]
    mov es:[0x20], ax
    mov ax, [{OLD2}]
    mov es:[0x22], ax
    mov al, 0x36
    out 0x43, al
    xor al, al
    out 0x40, al
    out 0x40, al
    in al, 0x61
    and al, 0xfc
    out 0x61, al
    mov cx, 0xf5
quiet:
    mov dx, 0x388
    mov al, cl
    out dx, al
    in al, dx
    in al, dx
    in al, dx
    in al, dx
    in al, dx
    in al, dx
    inc dx
    xor al, al
    out dx, al
    dec dx
    mov ah, 36
rest:
    in al, dx
    dec ah
    jnz rest
    loop quiet
    sti
    mov ax, 3
    int 0x10
    mov ax, 0x4c00
    int 0x21

{HOOKS}
isr:
    push ds
    push es
    push ax
    push bx
    push si
    mov ax, cs
    mov ds, ax
    cmp byte ptr [{BUSY}], 0
    jne pass
    inc word ptr [{TICKS}]
    test word ptr [{TICKS}], 1
    jnz nolog
    mov bx, [{LOGPOS}]
    cmp bx, {LOGEND}
    jae nolog
    mov es, [{SDASEG}]
    mov si, [{SDAOFS}]
    mov ax, es:[si + 0x10]
    cmp ax, [{OWNPSP}]
    je stored
    mov [{GAMEPSP}], ax
    add ax, {FROM}
    mov es, ax
    {COUNT}
    mov [bx], ax
    mov al, cs:[{TICKS}]
    mov ah, cs:[{TICKHI}]
    mov [bx + 2], ax
stored:
    add bx, 4
    mov [{LOGPOS}], bx
nolog:
    dec word ptr [{WAIT}]
    jnz pass
    mov bx, [{POS}]
    mov ax, [bx + 2]
    cmp ax, 0xfffe
    jne feed
    mov al, 2
    out 0x70, al
    in al, 0x71
    mov ah, al
    xor al, al
    out 0x70, al
    in al, 0x71
    cmp ax, [{UNTIL}]
    jae finish
    mov word ptr [{WAIT}], 1
    jmp pass
feed:
    cmp ah, 0xff
    jne typed
    mov si, ax
    mov al, 0xd2
    out 0x64, al
    mov ax, si
    out 0x60, al
    jmp fed
typed:
    push di
    mov si, 0x40
    mov es, si
    mov di, es:[0x1c]
    mov si, di
    add si, 2
    cmp si, es:[0x82]
    jne inring
    mov si, es:[0x80]
inring:
    cmp si, es:[0x1a]
    je full
    mov es:[di], ax
    mov es:[0x1c], si
    pop di
fed:
    add bx, 4
    mov [{POS}], bx
    mov ax, [bx]
    mov [{WAIT}], ax
    jmp pass
full:
    pop di
    mov word ptr [{WAIT}], 1
pass:
    pop si
    pop bx
    pop ax
    pop es
    pop ds
    .byte 0x2e, 0xff, 0x2e
    .word {OLD}

finish:
    mov byte ptr [{BUSY}], 1
    mov ax, cs
    mov ss, ax
    mov sp, {STACK}
    mov es, ax
    cld
    in al, 0x21
    mov [{PICMASK}], al
    mov al, 0xff
    out 0x21, al
    mov al, 0x20
    out 0x20, al
    mov dx, 0x3c7
    xor al, al
    out dx, al
    mov dx, 0x3c9
    mov di, {DAC}
    mov cx, 768
colours:
    in al, dx
    stosb
    loop colours
    mov ah, 0x3c
    xor cx, cx
    mov dx, {NLOG}
    int 0x21
    jc nofile
    mov bx, ax
    mov ah, 0x40
    mov cx, {LOGLEN}
    mov dx, {LOG}
    int 0x21
    mov ah, 0x40
    mov cx, 40
    mov dx, {OLD}
    int 0x21
    mov ah, 0x40
    mov cx, 768
    mov dx, {DAC}
    int 0x21
    mov ah, 0x3e
    int 0x21
nofile:
    mov ah, 0x3c
    xor cx, cx
    mov dx, {NMEM}
    int 0x21
    jc nomem
    mov bx, ax
    xor si, si
piece:
    push ds
    mov ds, si
    xor dx, dx
    mov cx, 0x8000
    mov ah, 0x40
    int 0x21
    mov dx, 0x8000
    mov cx, 0x8000
    mov ah, 0x40
    int 0x21
    pop ds
    add si, 0x1000
    cmp si, 0xb000
    jne piece
    mov ah, 0x3e
    int 0x21
nomem:
    mov al, [{PICMASK}]
    out 0x21, al
    mov ax, 0x4c00
    int 0x21
'''.format(**a)
    return text, where


def build(polls):

    from keystone import KS_ARCH_X86, KS_MODE_16, Ks
    ks = Ks(KS_ARCH_X86, KS_MODE_16)

    def assemble(base):
        text, where = source(base, polls)
        return bytes(ks.asm(text, 0x100)[0]), where

    length = len(assemble(0x1000)[0])
    base = (0x100 + length + 15) & ~15
    code, where = assemble(base)
    if len(code) != length:
        raise SystemExit('the code changed its length between passes')
    data = bytearray(where['KEYS'] - base)

    def put(name, value):
        data[where[name] - base:where[name] - base + len(value)] = value

    put('POS', struct.pack('<H', where['KEYS']))
    put('LOGPOS', struct.pack('<H', where['LOG']))
    put('FCB', bytes(1) + b' ' * 11)
    data[where['FCB'] - base + 16:where['FCB'] - base + 28] = bytes(1) + b' ' * 11
    put('NKEYS', b'T1KEYS.BIN\0')
    put('NLOG', b'T1LOG.BIN\0')
    put('NMEM', b'T1MEM.BIN\0')
    return code + bytes(base - 0x100 - length) + bytes(data), where


if __name__ == '__main__':
    for name, polls in [('counter', False), ('polls', True)]:
        program, where = build(polls)
        where['TAIL'] = where['DAC']
        where['NGAME'] = where['DAC'] + 128
        if not polls:
            for field, mark in [('OFFSET', b'\xba\xab'), ('SEGMENT', b'\xbb\xab')]:
                assert program.count(mark) == 1
                where[field] = program.index(mark) + 0x100
        (HERE / (name + '.hex')).write_text(program.hex() + '\n', newline='\n')
        (HERE / (name + '.map')).write_text(''.join(f'{k} {v}\n' for k, v in where.items()), newline='\n')
        print(name, len(program))


