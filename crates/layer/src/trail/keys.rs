use super::texts::titled;
use chart::{Casting, Key};

pub type Pane = Vec<String>;

const ENTER: char = '~';
const ESCAPE: &str = "(ESC)";
const STEPS: (&str, &str) = ("A-W-D", "K");
const WALK: [(&str, &str); 3] = [("a", "TURN LEFT"), ("w", "GO FORWARD"), ("d", "TURN RIGHT")];
const KICK: (&str, &str) = ("k", "KICK A DOOR OPEN");
const SCORES: &str = "{ AND } ALTER";
const ARROWS: [(&str, &str); 2] = [("up", "RAISE THE SCORE"), ("down", "LOWER THE SCORE")];
const YES_OR_NO: &str = "(Y/N)";
const NUMBERS: &str = "(#)";
const LETTERS: [&str; 2] = ["(LETTER)", "(A)-(H)"];
const PEOPLE: [&str; 3] = ["WHO", "WHOM", "PERSON"];
const ASKED: char = '?';
const TYPED: char = '>';
const CURSOR: char = '_';
const SPELL: [(&str, &str); 2] = [("SPELL NAME ?", "fight"), ("CAST WHAT SPELL ?", "camp")];
const CASTERS: [&str; 2] = ["'S OPTIONS", " L"];
const LEADS: [&str; 3] = ["TO", "FOR", "WHEN"];
const GOES_ON: &str = "GO ON";
const DONE: &str = "DONE TYPING";
const PLACED: &str = ")>";
const HELPED: &str = "SHALL WE HELP";

#[derive(Clone, PartialEq, Debug)]
struct Choice {
    sign: char,
    is_listed: bool,
    text: String,
}

fn words(line: &str) -> impl Iterator<Item = (bool, &str)> {
    let mut is_apart = false;
    line.split(' ').filter_map(move |word| {
        let was_apart = std::mem::replace(&mut is_apart, word.is_empty());
        (!word.is_empty()).then_some((was_apart, word))
    })
}

fn begins(word: &str) -> Option<Choice> {
    let mut letters = word.chars();
    let (first, second) = (letters.next()?, letters.next()?);
    let rest = letters.as_str();
    let is_sign = first.is_ascii_uppercase() || first.is_ascii_digit() || first == '#';
    match second {
        ')' if is_sign => {
            let is_letter = first.is_ascii_uppercase();
            let text = if is_letter && !rest.is_empty() { format!("{first}{rest}") } else { rest.to_string() };
            Some(Choice { sign: first, is_listed: rest.is_empty() || first.is_ascii_digit(), text })
        }
        ENTER if first.is_ascii_uppercase() && !rest.is_empty() => Some(Choice { sign: ENTER, is_listed: false, text: format!("{first}{rest}") }),
        _ => None,
    }
}

fn choices(line: &str) -> Vec<Choice> {
    let (mut found, mut is_open): (Vec<Choice>, bool) = (Vec::new(), false);
    for (is_apart, word) in words(line) {
        if let Some(choice) = begins(word) {
            found.push(choice);
            is_open = true;
        } else if is_apart || word == "OR" {
            is_open = false;
        } else if let Some(last) = found.last_mut().filter(|_| is_open) {
            let space = if last.text.is_empty() { "" } else { " " };
            last.text = format!("{}{space}{word}", last.text);
        }
    }
    found.iter_mut().for_each(|choice| choice.text = choice.text.trim_end_matches([',', '.', ':']).to_string());
    found
}

fn after(line: &str, sign: &str) -> Option<String> {
    let mut words = words(line).skip_while(|(_, word)| word.trim_start_matches('(') != sign.trim_start_matches('('));
    words.next()?;
    let mut said = Vec::new();
    for (is_apart, word) in words {
        if (is_apart && !said.is_empty()) || word == "OR" || word.starts_with([ASKED, TYPED]) {
            break;
        }
        said.push(word.trim_matches([')', ',', '.', '!']));
        if word.ends_with([')', ',']) {
            break;
        }
    }
    if said.first().is_some_and(|first| LEADS.contains(first)) {
        said.remove(0);
    }
    Some(if said.is_empty() { GOES_ON.to_string() } else { said.join(" ") })
}

fn named(key: impl Into<String>, text: &str) -> Key {
    Key { key: key.into(), text: titled(text) }
}

fn holds(pane: &Pane, signs: &[&str]) -> bool {
    pane.iter().any(|line| signs.iter().any(|sign| line.contains(sign)))
}

fn listed(pane: &Pane, names: &[String], is_wanted: fn(char) -> bool) -> Vec<Key> {
    let lines = pane.iter().flat_map(|line| choices(line)).filter(|choice| choice.is_listed && is_wanted(choice.sign));
    let key = |Choice { sign, text, .. }: Choice| {
        let text = text.trim_start_matches(|letter: char| !letter.is_alphanumeric());
        let key = sign.to_ascii_lowercase();
        if names.iter().any(|name| name == text) { Key { key: key.into(), text: text.to_string() } } else { named(key, text) }
    };
    lines.map(key).collect()
}

fn people(party: &[String], said: &str) -> Vec<Key> {
    party.iter().enumerate().map(|(which, name)| Key { key: (which + 1).to_string(), text: format!("{said}{name}") }).collect()
}

fn unplaced(pane: &Pane, party: &[String]) -> Vec<Key> {
    let placed: Vec<&str> = pane.iter().filter_map(|line| line.split_once(')')).map(|(_, name)| name.trim()).collect();
    people(party, "").into_iter().filter(|key| !placed.contains(&key.text.as_str())).collect()
}

fn asked(line: &str, party: &[String]) -> Vec<Key> {
    let mut keys = Vec::new();
    for choice in choices(line) {
        match choice.sign {
            ENTER => keys.push(named("enter", &choice.text)),
            '#' => keys.extend(people(party, &format!("{} ", titled(&choice.text)))),
            sign if !choice.is_listed => keys.push(named(sign.to_ascii_lowercase(), &choice.text)),
            _ => {}
        }
    }
    let said: Vec<&str> = words(line).map(|(_, word)| word).collect();
    if said.contains(&STEPS.0) {
        keys.extend(WALK.map(|(key, text)| named(key, text)));
        keys.extend(said.contains(&STEPS.1).then(|| named(KICK.0, KICK.1)));
    }
    if line.contains(SCORES) {
        keys.extend(ARROWS.map(|(key, text)| named(key, text)));
    }
    if line.contains(YES_OR_NO) {
        keys.extend([named("y", "YES"), named("n", "NO")]);
    }
    keys.extend(after(line, &ENTER.to_string()).map(|text| named("enter", &text)));
    keys.extend(after(line, ESCAPE).map(|text| named("escape", &text)));
    keys
}

fn is_typed(pane: &Pane) -> bool {
    let last = pane.iter().rev().find_map(|line| words(line).last());
    last.is_some_and(|(_, word)| word == ASKED.to_string() || word.starts_with(TYPED) || word.ends_with(CURSOR))
}

pub fn casting(panes: &[Pane], party: &[String]) -> Option<Casting> {
    let (_, at) = SPELL.iter().find(|(question, _)| panes.first().is_some_and(|pane| holds(pane, &[question])))?;
    let is_head = |line: &String, name: &String| line.trim_start().strip_prefix(name.as_str()).is_some_and(|rest| CASTERS.iter().any(|sign| rest.starts_with(sign)));
    let who = party.iter().position(|name| panes.iter().filter_map(|pane| pane.first()).any(|line| is_head(line, name)))?;
    Some(Casting { who, at: at.to_string() })
}

pub fn keys(panes: &[Pane], party: &[String], others: &[String], ill: &[String]) -> Vec<Key> {
    let of = |pane: &Pane| pane.iter().flat_map(|line| asked(line, party)).collect::<Vec<_>>();
    let mut letters = panes.first().map(|pane| listed(pane, others, |sign| sign.is_ascii_uppercase())).unwrap_or_default();
    if letters.is_empty() && panes.iter().any(|pane| holds(pane, &[HELPED])) {
        letters = ill.iter().zip('a'..='t').map(|(name, letter)| Key { key: letter.into(), text: name.clone() }).collect();
    }
    if !letters.is_empty() {
        let question = panes.iter().find(|pane| holds(pane, &LETTERS)).map(of).unwrap_or_default();
        let own = panes.first().map(of).unwrap_or_default();
        return letters.into_iter().chain(own).chain(question).collect();
    }
    for pane in panes {
        if holds(pane, &[PLACED]) {
            return unplaced(pane, party);
        }
        let mut found = Vec::new();
        if holds(pane, &[NUMBERS]) {
            let is_person = pane.iter().flat_map(|line| words(line)).any(|(_, word)| PEOPLE.contains(&word));
            let things = panes.iter().map(|pane| listed(pane, others, |sign| sign.is_ascii_digit())).find(|things| !things.is_empty());
            found = if is_person { people(party, "") } else { things.unwrap_or_default() };
        }
        found.extend(of(pane));
        if !found.is_empty() {
            return found;
        }
        if is_typed(pane) {
            return vec![named("enter", DONE)];
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(panes: &[&[&str]]) -> String {
        let panes: Vec<Pane> = panes.iter().map(|pane| pane.iter().map(|line| line.to_string()).collect()).collect();
        let party = ["ARN".to_string(), "BRUM".to_string()];
        keys(&panes, &party, &["SHREEV".to_string()], &["SHREEV".to_string(), "TIVIS".to_string()]).iter().map(|key| format!("{}={}", key.key, key.text)).collect::<Vec<_>>().join("; ")
    }

    #[test]
    fn menus_give_their_letters() {
        assert_eq!(told(&[&["CASTLE"], &["G)ILGAMESH'S TAVERN", "E)DGE OF TOWN"]]), "g=Gilgamesh's Tavern; e=Edge of Town");
        assert_eq!(told(&[&["#)INSPECT", "R)EORDER", "L~EAVE"]]), "1=Inspect ARN; 2=Inspect BRUM; r=Reorder; enter=Leave");
        assert_eq!(told(&[&["P)OOL GOLD, OR L~EAVE"]]), "p=Pool Gold; enter=Leave");
        assert_eq!(told(&[&["F)IGHT OR L)EAVE"]]), "f=Fight; l=Leave");
    }

    #[test]
    fn the_maze_gives_its_line() {
        let line = "C)AMP S)TATUS I)NSPECT O)FF   A-W-D  K";
        let whole = "c=Camp; s=Status; i=Inspect; o=Off; a=Turn Left; w=Go Forward; d=Turn Right; k=Kick a Door Open";
        assert_eq!(told(&[&["  LIGHT"], &[line]]), whole);
        assert_eq!(told(&[&["    STAIRS UP", "TAKE THEM (Y/N) ?"], &[line]]), "y=Yes; n=No");
        assert_eq!(told(&[&["PRESS ~"], &["A LARGE SIGN"]]), "enter=Go on");
    }

    #[test]
    fn a_question_for_a_number_takes_its_list() {
        assert_eq!(told(&[&["WHO (#) WILL ENTER ?", "   ~ TO LEAVE"], &["1) SWORD"]]), "1=ARN; 2=BRUM; enter=Leave");
        assert_eq!(told(&[&["DROP ITEM (#) ?"], &["1) LONG SWORD       2)*LARGE SHIELD"]]), "1=Long Sword; 2=Large Shield");
        assert_eq!(told(&[&["FIGHT WHICH GROUP (#) ?"], &["1) 3 ORCS        (3)", "2) 1 KOBOLD      (1)"]]), "1=3 Orcs; 2=1 Kobold");
        assert_eq!(told(&[&["PURCHASE (#) (~ TO LEAVE) ? >"], &["1) LONG SWORD"]]), "1=Long Sword; enter=Leave");
        assert_eq!(told(&[&["A SKELETON DIES"], &["1) 1 SKELETON    (1)"]]), "");
    }

    #[test]
    fn a_list_of_letters_keeps_its_question() {
        assert_eq!(told(&[&["A) TARKIN", "B) SHREEV"], &[" (LETTER) SELECTS, ~ TO LEAVE"], &["A)DD"]]), "a=Tarkin; b=SHREEV; enter=Leave");
        assert_eq!(told(&[&["A) THE STABLES <FREE!>", "B) A COT. 10 GP/WEEK", "P)OOL GOLD, OR L~EAVE"]]), "a=The Stables <free!>; b=A Cot. 10 gp/week; p=Pool Gold; enter=Leave");
    }

    #[test]
    fn the_temple_names_those_it_can_help() {
        let temple = "  WELCOME TO THE TEMPLE OF CANT";
        assert_eq!(told(&[&["CASTLE"], &[temple, "  WHO (LETTER) SHALL WE HELP ?", "  ~ TO LEAVE"]]), "a=SHREEV; b=TIVIS; enter=Leave");
        assert_eq!(told(&[&["CASTLE"], &["THE DONATION WILL BE 100", "WHO (#) WILL TITHE ?", "~ TO LEAVE"]]), "1=ARN; 2=BRUM; enter=Leave");
    }

    #[test]
    fn a_new_order_takes_those_without_a_place() {
        assert_eq!(told(&[&["REORDERING:", "1)>", "2)"], &["#)INSPECT", "L~EAVE"]]), "1=ARN; 2=BRUM");
        assert_eq!(told(&[&["REORDERING:", "1) BRUM", "2)>"]]), "1=ARN");
    }

    #[test]
    fn the_points_of_a_new_character_move_with_the_arrows() {
        let scores = ["~ MOVES POINTER, { AND } ALTER", "VALUES. PRESS  (ESC) WHEN FINISHED."];
        assert_eq!(told(&[&scores]), "up=Raise the Score; down=Lower the Score; enter=Moves Pointer; escape=Finished");
    }

    #[test]
    fn what_is_typed_ends_with_enter() {
        assert_eq!(told(&[&["CAST WHAT SPELL ?", ""], &["R)EAD", "L~EAVE"]]), "enter=Done Typing");
        assert_eq!(told(&[&["    SPELL NAME ? >KAT_"], &["1) 3 ORCS        (3)"]]), "enter=Done Typing");
        assert_eq!(told(&[&["  "], &["1 ARN   N-FIG  4    8 ??????", "2 BRUM  N-MAG  9    8 ??????"]]), "");
    }

    #[test]
    fn the_caster_is_known_by_the_window() {
        let who = |panes: &[&[&str]]| {
            let panes: Vec<Pane> = panes.iter().map(|pane| pane.iter().map(|line| line.to_string()).collect()).collect();
            casting(&panes, &["ARN".to_string(), "BRUM".to_string()]).map(|casting| (casting.who, casting.at))
        };
        assert_eq!(who(&[&["       BRUM'S OPTIONS", "    SPELL NAME ? >_"], &["1) 3 ORCS"]]), Some((1, "fight".to_string())));
        assert_eq!(who(&[&["CAST WHAT SPELL ?", " ~ TO LEAVE", ">_"], &["ARN L  1 N-MAG DWARF"], &["# CHARACTER NAME", "1 ARN", "2 BRUM"]]), Some((0, "camp".to_string())));
        assert_eq!(who(&[&["BRUM'S OPTIONS", "S)PELL"]]), None);
        assert_eq!(who(&[&["CAST SPELL ON GROUP (#) ?"], &["BRUM'S OPTIONS"]]), None);
    }
}
