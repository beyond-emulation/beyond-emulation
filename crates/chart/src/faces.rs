use crate::Face;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serializer};

const LETTERS: [(Face, char); 5] =
    [(Face::Unknown, '?'), (Face::Open, 'o'), (Face::Wall, 'w'), (Face::Door, 'd'), (Face::Secret, 's')];

pub fn serialize<S: Serializer>(faces: &[Face; 4], to: S) -> Result<S::Ok, S::Error> {
    let letter = |face: &Face| LETTERS.iter().find(|(known, _)| known == face).map_or('?', |(_, letter)| *letter);
    to.serialize_str(&faces.iter().map(letter).collect::<String>())
}

pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<[Face; 4], D::Error> {
    let text = String::deserialize(from)?;
    let face = |letter: char| LETTERS.iter().find(|(_, known)| *known == letter).map(|(face, _)| *face);
    let faces: Option<Vec<Face>> = text.chars().map(face).collect();
    faces
        .and_then(|faces| faces.try_into().ok())
        .ok_or_else(|| D::Error::custom(format!("faces are four of ? o w d s, north east south west, not {text}")))
}
