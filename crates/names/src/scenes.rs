use super::*;

pub fn say(s: &mut Session, reader: &Place, key: &str, ms: u64) -> Result<String> {
    until(s, reader, key, ms, None)
}

fn until(
    s: &mut Session,
    reader: &Place,
    key: &str,
    ms: u64,
    target: Option<&str>,
) -> Result<String> {
    s.probe(std::slice::from_ref(reader))?;
    if !key.is_empty() {
        type_key(s, key)?;
    }
    let end = s.clock() + ms;
    let mut said = Vec::new();
    let mut reached = false;
    while s.clock() < end {
        if let Step::Before(pc) = s.next()? {
            if &pc == reader {
                let src = access(s, &pc)?;
                let c = bytes(s, &src, 1)?[0];
                said.push(if c.is_ascii_graphic() { c } else { b' ' });
                if target.is_some_and(|t| said.ends_with(t.as_bytes())) {
                    reached = true
                }
            }
        }
        if reached && !s.mid_frame() {
            break;
        }
    }
    s.probe(&[])?;
    if let Some(t) = target.filter(|_| !reached) {
        return Err(format!(
            "waiting for {t}, last text {}",
            String::from_utf8_lossy(&said[said.len().saturating_sub(100)..])
        ));
    }
    String::from_utf8(said).map_err(|e| e.to_string())
}
