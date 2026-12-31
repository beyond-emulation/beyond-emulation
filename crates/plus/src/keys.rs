pub(crate) type Cells = [String; 3];

const PAD: [&str; 14] = ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "L", "R", "stick", "click", "Back", "Start"];
const KEYS: [&str; 24] = [
    "esc", "enter", "space", "tab", "home", "end", "pageup", "pagedown", "insert", "delete", "backspace", "ctrl", "alt", "shift", "left", "right", "up", "down", "arrow", "arrows", "wasd", "wheel",
    "click", "mouse",
];
const JOINS: [&str; 5] = ["/", "+", "then", "or", "and"];

const WALKS: [&str; 4] = ["up", "down", "left", "right"];

pub(crate) fn single(cell: &str) -> Option<usize> {
    let name = cell.trim().to_ascii_lowercase().replace(' ', "");
    machine::key_number(&name).filter(|_| !name.is_empty() && !WALKS.contains(&name.as_str()))
}

fn is_pad(text: &str) -> bool {
    text.split(' ').all(|word| PAD.contains(&word))
}

fn is_key(word: &str) -> bool {
    let low = word.to_ascii_lowercase();
    let is_numbered = low.strip_prefix('f').is_some_and(|number| number.parse::<u8>().is_ok());
    word.chars().count() == 1 && !JOINS.contains(&word) || is_numbered || KEYS.contains(&low.as_str()) || machine::key_number(word).is_some()
}

fn parted(text: &str) -> (String, String) {
    let words: Vec<_> = text.split(' ').collect();
    let mut taken = 0;
    while taken < words.len() {
        let joins = usize::from(taken > 0 && JOINS.contains(&words[taken]));
        match words.get(taken + joins) {
            Some(word) if is_key(word) && (taken == 0 || joins > 0 || !word.starts_with(char::is_lowercase)) => taken += joins + 1,
            _ => break,
        }
    }
    (words[..taken].join(" "), words[taken..].join(" "))
}

fn risen(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

pub(crate) fn named(key: &str) -> String {
    let one = |word: &str| {
        let sided = |side: &str| word.strip_prefix(side).filter(|rest| ["ctrl", "alt", "shift"].contains(rest)).map(|rest| format!("{} {}", risen(side), risen(rest)));
        sided("left").or_else(|| sided("right")).unwrap_or_else(|| if JOINS.contains(&word) { word.to_string() } else { risen(word) })
    };
    let words: Vec<_> = key.split(' ').collect();
    let held = words[0].split_once('+').map(|(held, _)| held).filter(|held| words.iter().all(|word| word.strip_prefix(held).is_some_and(|rest| rest.starts_with('+'))));
    let mut all: Vec<_> = words.iter().map(|word| held.map_or(*word, |held| &word[held.len() + 1..])).map(one).collect();
    all.dedup();
    let all = all.join(" ");
    held.map_or(all.clone(), |held| format!("{} + {all}", held.split('/').map(one).collect::<Vec<_>>().join(" + ")))
}

pub(crate) fn rows(line: &str) -> Vec<Cells> {
    let parts: Vec<_> = line.split("  ").map(str::trim).filter(|part| !part.is_empty()).collect();
    let cells = |key: &str, pad: &str, what: &str| [named(key), pad.to_string(), risen(what)];
    match parts[..] {
        [] => Vec::new(),
        [text] => vec![cells("", "", text)],
        [pad, what] if line.starts_with(' ') && is_pad(pad) => vec![cells("", pad, what)],
        [key, what] => vec![cells(key, "", what)],
        [key, pad, what] if is_pad(pad) => vec![cells(key, pad, what)],
        _ => {
            let mut rows: Vec<Cells> = Vec::new();
            for part in parts {
                let (key, what) = parted(part);
                match rows.last_mut() {
                    Some(last) if key.is_empty() && last[2].is_empty() => last[2] = risen(&what),
                    _ if key.is_empty() => rows.push(cells(&what, "", "")),
                    _ => rows.push(cells(&key, "", &what)),
                }
            }
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_line_with_one_key_presses_it() {
        let is_one = |cell: &str| super::single(cell).is_some();
        assert!(["E", "Enter", "F5", "Left Ctrl", "Space", "1"].into_iter().all(is_one));
        assert!(!["", "Up", "WASD / Arrows", "D then Q", "Home / End", "Fight", "Left Ctrl + W"].into_iter().any(is_one));
    }

    #[test]
    fn lines_of_the_games() {
        for (line, told) in [
            ("E      Y        get in, out, talk, take", "E|Y|Get in, out, talk, take"),
            ("       L stick  pull back to climb", "|L stick|Pull back to climb"),
            ("Tab Q  X        next weapon, the one before", "Tab Q|X|Next weapon, the one before"),
            ("p      Start    pause, go on", "P|Start|Pause, go on"),
            ("Arrows walk or turn. Home and End step lists.", "||Arrows walk or turn. Home and End step lists."),
            ("M map   E rest   V view   Home / End list", "M||Map;E||Rest;V||View;Home / End||List"),
            ("Flight   M map / scan   A aim   D then Q end turn", "Flight||;M||Map / scan;A||Aim;D then Q||End turn"),
            ("Mission   arrows move or turn   Q Next", "Mission||;Arrows||Move or turn;Q||Next"),
            ("WASD / arrows move   J / Space whip   K / Ctrl jump", "WASD / Arrows||Move;J / Space||Whip;K / Ctrl||Jump"),
            ("f4  Help / back   Home centres helm", "F4||Help / back;Home||Centres helm"),
            ("leftctrl+w leftctrl+a leftctrl+s leftctrl+d  Walk", "Left Ctrl + W A S D||Walk"),
            ("up up  Forward or north", "Up||Forward or north"),
            ("First prompt    Enter, then Y to go on", "First Prompt||Enter, then Y to go on"),
        ] {
            assert_eq!(super::rows(line).iter().map(|row| row.join("|")).collect::<Vec<_>>().join(";"), told);
        }
    }
}
