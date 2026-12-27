## The language of a rewritten routine

A `.rw` file holds one routine. Our routine must leave, at every service it asks for and at its return, the same registers, the same memory and the flags that are read later. How it gets there is free: name things, use loops, functions, records and tables. One statement on a line.

```
routine draw_people at PART+01234;
const EACH = 0x40;
record Person 0x40 { kind: word @ 0, x: sword @ 2, name: [byte] @ 0x10, items: [word; 4] @ 0x20 }
place people: [Person] = ds:0x100;
place map: [byte] = es:0;
service lookup = 0x1240;
service say = 0x1260 -> 0x1268;
exit other = 0x1300;

fn clamp(value, most) {
    if value > most { return most; }
    return value;
}

{
    let who = bx / EACH;
    for step in 0..4 {
        people[who].items[step] = 0;
    }
    push(cx);
    ax = people[who].kind;
    lookup();
    cx = pop();
    if carry {
        return;
    }
    al = map[clamp(di, 63)];
    compare(al, 5);
}
```

- **Numbers** are whole numbers with a sign and room to spare. A register or a place in memory cuts them to its size when it is written. `signed(x)` reads a word as signed, `signed8(x)` a byte; `word(x)`, `byte(x)`, `low(x)`, `high(x)`, `min`, `max`, `abs`. Operators as in Rust, `/` and `%` round toward zero, `>>` keeps the sign, `!` is not, `~` turns the bits. A condition is any number, 0 is no.
- **Registers** are variables: `ax al ah .. si di bp sp ds es ss cs eax ..`. They are what the original and its services see. `let` makes a variable of our own, which nobody outside sees; it can be given a new value later.
- **Flags** `carry zero sign overflow parity adjust direction interrupts` can be read and set (`carry = true;`). `compare(a, b)` sets them as the original's comparison of words does, `compare8` of bytes, `tested(a)` and `tested8(a)` as `test` and `or` do, `added(a, b)` and `added8` as an addition. Only the flags named at a service or return as read later need to be right; `direction` and `interrupts` always.
- **Memory**: `byte[ds:si + 2]`, `word[ss:bp - 4]`, `sbyte`, `sword`, `long`, for reading and writing; the offset stays within 64 K. A `place` gives such an address a name and a shape: a plain value, a record, or a row `[kind]`, `[kind; bytes from one to the next]`, where the kind is any of the above or a record. A `const` may be reckoned from others. The segment is a register or a number. A record also lies over any address: `Person[ds:who].kind`, where `who` may be a `let`. `copy(ds:from, es:to, bytes)`, `fill(es:to, value, bytes)`, `fill_words(es:to, value, words)` go upward.
- **Services** are the original's own calls, interrupts and port instructions, named by the address of that instruction. `lookup();` hands over with the registers and memory as they are; the original answers; after it the registers hold what came back. `-> address` is needed when it does not come back right behind the instruction. An `exit` is a jump out of the routine: `leave other;`.
- **The stack**: `push(value);` and `pop()` where a service or the caller sees it; what lies below `sp` at a service is not compared. At `return` sp must be where the original has it at its return instruction.
- **Ways**: `if .. else if .. else`, `while`, `loop`, `for i in from..to`, `..=`, `match value { 1 => { .. } 2 | 5..=7 => { .. } _ => { .. } }`, `break`, `continue`, `return`, functions with values. A function may ask for services and set registers like the routine itself. `//` starts a remark.
