use crate::code::Known;
use crate::mind::{whole_32, Did, Host, Mind, Thing, Value};

const LONGEST: f64 = 16_777_216.0;

fn shut(value: f64, count: usize) -> usize {
    if value.is_nan() {
        0
    } else if value < 0.0 {
        (count as f64 + value.trunc()).max(0.0) as usize
    } else {
        value.min(count as f64) as usize
    }
}

fn rounded(number: f64) -> f64 {
    (number + 0.5).floor()
}

impl Mind {
    fn span(&self, given: &[Value], first: usize, count: usize) -> (usize, usize) {
        let read = |n: usize, usual: usize| match given.get(n) {
            None | Some(Value::Undefined) => usual,
            Some(&value) => shut(self.number(value), count),
        };
        let (from, to) = (read(first, 0), read(first + 1, count));
        (from, to.max(from))
    }

    fn math(&mut self, name: &str, given: &[Value]) -> Did<Value> {
        let read = |n: usize| given.get(n).map_or(f64::NAN, |&value| self.number(value));
        let all = || given.iter().map(|&value| self.number(value));
        let any_nan = || all().any(f64::is_nan);
        Ok(Value::Number(match name {
            "floor" => read(0).floor(),
            "ceil" => read(0).ceil(),
            "trunc" => read(0).trunc(),
            "round" => rounded(read(0)),
            "abs" => read(0).abs(),
            "sqrt" => read(0).sqrt(),
            "sin" => read(0).sin(),
            "cos" => read(0).cos(),
            "log2" => read(0).log2(),
            "sign" => if read(0) == 0.0 || read(0).is_nan() { read(0) } else { read(0).signum() },
            "hypot" => all().map(|one| one * one).sum::<f64>().sqrt(),
            "pow" => read(0).powf(read(1)),
            "imul" => whole_32(read(0)).wrapping_mul(whole_32(read(1))) as f64,
            "min" => if any_nan() { f64::NAN } else { all().fold(f64::INFINITY, f64::min) },
            "max" => if any_nan() { f64::NAN } else { all().fold(f64::NEG_INFINITY, f64::max) },
            other => return self.error(&format!("Math.{other} is not a function")),
        }))
    }

    pub(crate) fn known_call(&mut self, _host: &mut dyn Host, function: Value, given: &[Value]) -> Did<Value> {
        let first = given.first().copied();
        match function {
            Value::Known(Known::Number) => Ok(Value::Number(first.map_or(0.0, |value| self.number(value)))),
            Value::Known(Known::Text) => {
                let text = first.map_or(String::new(), |value| self.told(value));
                Ok(self.text(&text))
            }
            Value::Known(Known::List) => self.fresh(Known::List, given),
            Value::Known(Known::Error) => self.fresh(Known::Error, given),
            _ => self.error("this is not a function"),
        }
    }

    fn sized(&mut self, count: f64) -> Did<usize> {
        if (0.0..=LONGEST).contains(&count) && count.trunc() == count { Ok(count as usize) } else { self.error("Invalid array length") }
    }

    pub(crate) fn fresh(&mut self, known: Known, given: &[Value]) -> Did<Value> {
        let first = given.first().copied().unwrap_or(Value::Undefined);
        let thing = match known {
            Known::Bytes => match (first, self.items(first)) {
                (_, Some(items)) => Thing::Bytes(items.into_iter().map(|item| self.int(item) as u8).collect()),
                (Value::Undefined, _) => Thing::Bytes(Vec::new()),
                _ => Thing::Bytes(vec![0; self.sized(self.number(first))?]),
            },
            Known::List => match (given.len(), first) {
                (1, Value::Number(count)) => Thing::List(vec![Value::Undefined; self.sized(count)?]),
                _ => Thing::List(given.to_vec()),
            },
            Known::Map => {
                let mut pairs: Vec<(Value, Value)> = Vec::new();
                for item in self.items(first).unwrap_or_default() {
                    let pair = self.items(item).unwrap_or_default();
                    let part = |n: usize| pair.get(n).copied().unwrap_or(Value::Undefined);
                    match pairs.iter().position(|known| self.same(known.0, part(0))) {
                        Some(at) => pairs[at].1 = part(1),
                        None => pairs.push((part(0), part(1))),
                    }
                }
                Thing::Map(pairs)
            }
            Known::Error => {
                let text = if first == Value::Undefined { String::new() } else { self.told(first) };
                let text = self.text(&text);
                return Ok(self.dict(&[("message", text)]));
            }
            _ => return self.error("this cannot be made with new"),
        };
        Ok(self.make(thing))
    }

    fn from(&mut self, host: &mut dyn Host, given: &[Value]) -> Did<Vec<Value>> {
        let first = given.first().copied().unwrap_or(Value::Undefined);
        let mut items = match self.items(first) {
            Some(items) => items,
            None => {
                let count = self.number(self.field(first, "length"));
                vec![Value::Undefined; if count.is_nan() { 0 } else { self.sized(count.trunc().max(0.0))? }]
            }
        };
        if let Some(&function) = given.get(1).filter(|function| **function != Value::Undefined) {
            for (n, item) in items.iter_mut().enumerate() {
                *item = self.call(host, function, &[*item, Value::Number(n as f64)])?;
            }
        }
        Ok(items)
    }

    fn sorted(&mut self, host: &mut dyn Host, mut items: Vec<Value>, by: Option<Value>, numbers: bool) -> Did<Vec<Value>> {
        if items.len() < 2 {
            return Ok(items);
        }
        let right = items.split_off(items.len() / 2);
        let left = self.sorted(host, items, by, numbers)?;
        let right = self.sorted(host, right, by, numbers)?;
        let (mut out, mut a, mut b) = (Vec::with_capacity(left.len() + right.len()), 0, 0);
        while a < left.len() && b < right.len() {
            let later = match by {
                Some(function) => {
                    let order = self.call(host, function, &[left[a], right[b]])?;
                    self.number(order) > 0.0
                }
                None if numbers => self.number(left[a]) > self.number(right[b]),
                None => self.told(left[a]).encode_utf16().gt(self.told(right[b]).encode_utf16()),
            };
            out.push(if later { right[b] } else { left[a] });
            (a, b) = (a + !later as usize, b + later as usize);
        }
        out.extend_from_slice(&left[a..]);
        out.extend_from_slice(&right[b..]);
        Ok(out)
    }

    fn put_back(&mut self, of: Value, items: Vec<Value>) {
        let bytes: Vec<u8> = items.iter().map(|&item| self.int(item) as u8).collect();
        if let Some(to) = self.bytes_in(of) {
            to.iter_mut().zip(bytes).for_each(|(to, byte)| *to = byte);
        } else if let Value::Ref(at) = of {
            self.heap[at as usize] = Thing::List(items);
        }
    }

    fn list_in(&mut self, of: Value) -> Option<&mut Vec<Value>> {
        match of {
            Value::Ref(at) => match &mut self.heap[at as usize] {
                Thing::List(items) => Some(items),
                _ => None,
            },
            _ => None,
        }
    }

    fn like(&mut self, bytes: bool, items: Vec<Value>) -> Value {
        let thing = if bytes { Thing::Bytes(items.into_iter().map(|item| self.int(item) as u8).collect()) } else { Thing::List(items) };
        self.make(thing)
    }

    fn pairs(&mut self, of: Value, name: &str, given: &[Value]) -> Option<Value> {
        let Some(Thing::Map(pairs)) = self.thing(of) else { return None };
        let read = |n: usize| given.get(n).copied().unwrap_or(Value::Undefined);
        let found = pairs.iter().position(|pair| self.same(pair.0, read(0)));
        let Value::Ref(at) = of else { return None };
        let Thing::Map(pairs) = &mut self.heap[at as usize] else { return None };
        Some(match name {
            "get" => found.map_or(Value::Undefined, |found| pairs[found].1),
            "has" => Value::Bool(found.is_some()),
            "set" => {
                match found {
                    Some(found) => pairs[found].1 = read(1),
                    None => pairs.push((read(0), read(1))),
                }
                of
            }
            _ => return None,
        })
    }

    pub(crate) fn method(&mut self, host: &mut dyn Host, of: Value, name: u32, given: &[Value]) -> Did<Value> {
        let name = self.name_text(name).to_string();
        let read = |n: usize| given.get(n).copied().unwrap_or(Value::Undefined);
        let odd = |mind: &mut Mind| {
            let text = format!("{}.{name} is not a function", mind.told(of).chars().take(20).collect::<String>());
            mind.error(&text)
        };
        match of {
            Value::Known(Known::Math) => return self.math(&name, given),
            Value::Known(Known::List | Known::Bytes) if name == "from" => {
                let items = self.from(host, given)?;
                return Ok(self.like(of == Value::Known(Known::Bytes), items));
            }
            Value::Known(Known::List | Known::Bytes) if name == "of" => return Ok(self.like(of == Value::Known(Known::Bytes), given.to_vec())),
            Value::Known(Known::List) if name == "isArray" => return Ok(Value::Bool(matches!(self.thing(read(0)), Some(Thing::List(_))))),
            Value::Known(Known::Number) if name == "isInteger" => return Ok(Value::Bool(matches!(read(0), Value::Number(number) if number.trunc() == number && number.is_finite()))),
            Value::Undefined | Value::Null => {
                let text = format!("Cannot read properties of {} (reading '{name}')", self.told(of));
                return self.error(&text);
            }
            Value::Number(number) if name == "toString" => {
                let text = match read(0) {
                    Value::Number(16.0) => format!("{:x}", number as i64),
                    _ => self.told(of),
                };
                return Ok(self.text(&text));
            }
            Value::Known(_) | Value::Number(_) | Value::Bool(_) => return odd(self),
            Value::Ref(_) => {}
        }
        if let Some(done) = self.pairs(of, &name, given) {
            return Ok(done);
        }
        let bytes = self.bytes_of(of).map(<[u8]>::len);
        match (name.as_str(), bytes) {
            ("subarray", Some(count)) => {
                let (from, to) = self.span(given, 0, count);
                let Value::Ref(at) = of else { return odd(self) };
                let (whole, start) = match self.heap[at as usize] {
                    Thing::View { of, start, .. } => (of, start),
                    _ => (at, 0),
                };
                return Ok(self.make(Thing::View { of: whole, start: start + from as u32, len: (to - from) as u32 }));
            }
            ("set", Some(count)) => {
                let at = given.get(1).map_or(0.0, |&at| self.number(at));
                let source = match self.bytes_of(read(0)) {
                    Some(bytes) => bytes.to_vec(),
                    None => self.items(read(0)).unwrap_or_default().into_iter().map(|item| self.int(item) as u8).collect(),
                };
                if at < 0.0 || at as usize + source.len() > count {
                    return self.error("offset is out of bounds");
                }
                if let Some(to) = self.bytes_in(of) {
                    to[at as usize..at as usize + source.len()].copy_from_slice(&source);
                }
                return Ok(Value::Undefined);
            }
            ("fill", Some(count)) => {
                let (value, (from, to)) = (self.int(read(0)) as u8, self.span(given, 1, count));
                if let Some(bytes) = self.bytes_in(of) {
                    bytes[from..to].fill(value);
                }
                return Ok(of);
            }
            ("slice", Some(count)) => {
                let (from, to) = self.span(given, 0, count);
                let part = self.bytes_of(of).map(|bytes| bytes[from..to].to_vec()).unwrap_or_default();
                return Ok(self.make(Thing::Bytes(part)));
            }
            ("copyWithin", Some(count)) => {
                let (to, (from, end)) = (shut(self.number(read(0)), count), self.span(given, 1, count));
                let end = end.min(from + count - to);
                if let Some(bytes) = self.bytes_in(of) {
                    bytes.copy_within(from..end, to);
                }
                return Ok(of);
            }
            _ => {}
        }
        let Some(mut items) = self.items(of) else { return odd(self) };
        let count = items.len();
        let number = |n: usize| Value::Number(n as f64);
        Ok(match name.as_str() {
            "map" => {
                for (n, item) in items.iter_mut().enumerate() {
                    *item = self.call(host, read(0), &[*item, number(n), of])?;
                }
                self.like(bytes.is_some(), items)
            }
            "forEach" | "some" | "every" | "find" | "findIndex" | "filter" => {
                let mut kept = Vec::new();
                for (n, &item) in items.iter().enumerate() {
                    let answer = self.call(host, read(0), &[item, number(n), of])?;
                    match (name.as_str(), self.truth(answer)) {
                        ("some", true) => return Ok(Value::Bool(true)),
                        ("every", false) => return Ok(Value::Bool(false)),
                        ("find", true) => return Ok(item),
                        ("findIndex", true) => return Ok(number(n)),
                        ("filter", true) => kept.push(item),
                        _ => {}
                    }
                }
                match name.as_str() {
                    "some" => Value::Bool(false),
                    "every" => Value::Bool(true),
                    "findIndex" => Value::Number(-1.0),
                    "filter" => self.like(bytes.is_some(), kept),
                    _ => Value::Undefined,
                }
            }
            "reduce" => {
                let mut rest = items.into_iter().enumerate();
                let mut sum = match given.get(1) {
                    Some(&start) => start,
                    None => match rest.next() {
                        Some((_, first)) => first,
                        None => return self.error("Reduce of empty array with no initial value"),
                    },
                };
                for (n, item) in rest {
                    sum = self.call(host, read(0), &[sum, item, number(n), of])?;
                }
                sum
            }
            "indexOf" | "includes" => {
                let from = given.get(1).map_or(0, |&from| shut(self.number(from), count));
                let found = (from..count).find(|&n| self.same(items[n], read(0)));
                match name.as_str() {
                    "includes" => Value::Bool(found.is_some()),
                    _ => found.map_or(Value::Number(-1.0), number),
                }
            }
            "join" => {
                let between = if read(0) == Value::Undefined { ",".to_string() } else { self.told(read(0)) };
                let text = items.iter().map(|&item| if matches!(item, Value::Undefined | Value::Null) { String::new() } else { self.told(item) }).collect::<Vec<_>>().join(&between);
                self.text(&text)
            }
            "at" => {
                let at = self.number(read(0));
                let at = if at < 0.0 { at + count as f64 } else { at };
                if at >= 0.0 { items.get(at as usize).copied().unwrap_or(Value::Undefined) } else { Value::Undefined }
            }
            "slice" => {
                let (from, to) = self.span(given, 0, count);
                self.like(bytes.is_some(), items[from..to].to_vec())
            }
            "concat" => {
                for &more in given {
                    match self.thing(more) {
                        Some(Thing::List(list)) => items.extend_from_slice(list),
                        _ => items.push(more),
                    }
                }
                self.like(false, items)
            }
            "entries" => {
                let pairs = items.into_iter().enumerate().map(|(n, item)| self.make(Thing::List(vec![number(n), item]))).collect();
                self.like(false, pairs)
            }
            "keys" => self.like(false, (0..count).map(number).collect()),
            "flat" => {
                let mut flat = Vec::new();
                for item in items {
                    match self.thing(item) {
                        Some(Thing::List(list)) => flat.extend_from_slice(list),
                        _ => flat.push(item),
                    }
                }
                self.like(false, flat)
            }
            "sort" => {
                let by = given.first().copied().filter(|by| *by != Value::Undefined);
                let sorted = self.sorted(host, items, by, bytes.is_some())?;
                self.put_back(of, sorted);
                of
            }
            "reverse" => {
                items.reverse();
                self.put_back(of, items);
                of
            }
            "fill" => {
                let (from, to) = self.span(given, 1, count);
                items[from..to].fill(read(0));
                self.put_back(of, items);
                of
            }
            "charCodeAt" => {
                let text = self.told(of);
                text.encode_utf16().nth(self.int(read(0)).max(0) as usize).map_or(Value::Number(f64::NAN), |unit| Value::Number(unit as f64))
            }
            "pop" | "shift" | "unshift" | "splice" => {
                let (from, taken) = match name.as_str() {
                    "pop" => (count.saturating_sub(1), 1.min(count)),
                    "shift" => (0, 1.min(count)),
                    "unshift" => (0, 0),
                    _ => {
                        let from = shut(self.number(read(0)), count);
                        (from, given.get(1).map_or(count - from, |&many| (self.number(many).max(0.0) as usize).min(count - from)))
                    }
                };
                let more = match name.as_str() {
                    "unshift" => given,
                    "splice" => given.get(2..).unwrap_or_default(),
                    _ => &[],
                };
                let Some(list) = self.list_in(of) else { return odd(self) };
                let gone: Vec<Value> = list.splice(from..from + taken, more.iter().copied()).collect();
                let left = list.len();
                match name.as_str() {
                    "splice" => self.like(false, gone),
                    "unshift" => number(left),
                    _ => gone.first().copied().unwrap_or(Value::Undefined),
                }
            }
            _ => return odd(self),
        })
    }
}
