use crate::side::Curve;
use game::Game;
use session::{Place, Register};
use toml::{Table, Value};

pub const FILE: &str = "picture/picture.toml";

#[derive(Clone, PartialEq, Debug)]
pub struct Turned<At> {
    pub at: At,
    pub turn: f64,
    pub grain: f64,
    pub least: Option<f64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Square<At> {
    pub at: At,
    pub of: At,
    pub size: u16,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Disc<At> {
    pub at: At,
    pub middle: [usize; 2],
    pub far: usize,
    pub limits: [At; 4],
    pub code: [At; 2],
}

#[derive(Clone, Debug)]
pub struct Curved {
    pub at: Place,
    pub bytes: usize,
    pub curve: Curve,
}

#[derive(Clone, Debug)]
pub struct Moving {
    pub first: Place,
    pub each: usize,
    pub count: usize,
    pub same: Vec<usize>,
    pub only: Option<u16>,
    pub free: u16,
    pub words: Vec<usize>,
    pub pairs: Vec<[usize; 2]>,
    pub turned: Vec<Turned<usize>>,
    pub near: f64,
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub words: Vec<Place>,
    pub turned: Vec<Turned<Place>>,
    pub pairs: Vec<[Place; 2]>,
    pub squares: Vec<Square<Place>>,
    pub near: f64,
    pub tables: Vec<Curved>,
    pub skip: Vec<Place>,
    pub moving: Vec<Moving>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub on: bool,
    pub camera: Option<Camera>,
    pub from: Place,
    pub world: Place,
    pub done: Place,
    pub picture: Place,
    pub dots: (usize, usize),
    pub other: usize,
    pub borders: [Vec<f32>; 4],
    pub ground: Place,
    pub ground_colour: u8,
    pub ground_rows: [usize; 2],
    pub edge: Place,
    pub ends: [usize; 4],
    pub count: Option<Place>,
    pub start: [u16; 2],
    pub face: Place,
    pub colour: Place,
    pub rows: [Place; 2],
    pub fill: [Place; 2],
    pub disc: Option<Disc<Place>>,
}

fn text<'a>(from: &'a Table, name: &str) -> Result<&'a str, String> {
    from.get(name).and_then(Value::as_str).ok_or_else(|| format!("{FILE}: no {name}"))
}

pub fn place(from: &Table, name: &str) -> Result<Place, String> {
    text(from, name)?.parse()
}

fn list<'a>(from: &'a Table, name: &str) -> Result<&'a Vec<Value>, String> {
    from.get(name).and_then(Value::as_array).ok_or_else(|| format!("{FILE}: no list {name}"))
}

fn numbers(from: &Table, name: &str) -> Result<Vec<i64>, String> {
    list(from, name)?.iter().map(|one| one.as_integer().ok_or_else(|| format!("{FILE}: {name} is a list of numbers"))).collect()
}

fn part<'a>(all: &'a Table, name: &str) -> Result<&'a Table, String> {
    all.get(name).and_then(Value::as_table).ok_or_else(|| format!("{FILE}: no [{name}]"))
}

fn two(from: &Table, name: &str) -> Result<[Place; 2], String> {
    let places = list(from, name)?.iter().map(|one| one.as_str().unwrap_or_default().parse()).collect::<Result<Vec<Place>, _>>()?;
    places.try_into().map_err(|_| format!("{FILE}: {name} are two places"))
}

fn which(register: Register) -> Result<usize, String> {
    let which = register.get(&std::array::from_fn(|at| at as u32)) as usize;
    if which < 8 { Ok(which) } else { Err(format!("{FILE}: an edge needs whole registers")) }
}

fn places(from: &Table, name: &str) -> Result<Vec<Place>, String> {
    list(from, name)?.iter().map(|one| one.as_str().unwrap_or_default().parse()).collect()
}

fn number(from: &Table, name: &str) -> Result<f64, String> {
    let value = from.get(name).ok_or_else(|| format!("{FILE}: no number {name}"))?;
    value.as_float().or(value.as_integer().map(|whole| whole as f64)).ok_or_else(|| format!("{FILE}: {name} is no number"))
}

fn rows<'a>(from: &'a Table, name: &str) -> Result<Vec<&'a Vec<Value>>, String> {
    list(from, name)?.iter().map(|row| row.as_array().ok_or_else(|| format!("{FILE}: {name} is a list of lists"))).collect()
}

impl Moving {
    fn read(told: &Table) -> Result<Moving, String> {
        let offsets = |name: &str| numbers(told, name).map(|all| all.into_iter().map(|one| one as usize).collect::<Vec<usize>>());
        let couples = |name: &str| -> Result<Vec<[i64; 2]>, String> {
            rows(told, name)?.into_iter().map(|row| match row.iter().filter_map(Value::as_integer).collect::<Vec<i64>>().as_slice() {
                [a, b] => Ok([*a, *b]),
                _ => Err(format!("{FILE}: {name} is a list of pairs of numbers")),
            }).collect()
        };
        Ok(Moving {
            first: place(told, "first")?,
            each: number(told, "each")? as usize,
            count: number(told, "count")? as usize,
            same: offsets("same")?,
            only: if told.contains_key("only") { Some(number(told, "only")? as i64 as u16) } else { None },
            free: number(told, "free")? as i64 as u16,
            words: offsets("words")?,
            pairs: couples("pairs")?.into_iter().map(|pair| pair.map(|one| one as usize)).collect(),
            turned: couples("turned")?.into_iter().map(|[at, turn]| Turned { at: at as usize, turn: turn as f64, grain: 1.0, least: None }).collect(),
            near: number(told, "near")?,
        })
    }
}

impl Disc<Place> {
    fn read(all: &Table) -> Result<Option<Disc<Place>>, String> {
        if all.get("disc").is_none() {
            return Ok(None);
        }
        let disc = part(all, "disc")?;
        let whole = |one: &Value| which(one.as_str().unwrap_or_default().parse()?);
        let middle = list(disc, "middle")?.iter().map(whole).collect::<Result<Vec<usize>, _>>()?;
        Ok(Some(Disc {
            at: place(disc, "at")?,
            middle: middle.try_into().map_err(|_| format!("{FILE}: the middle of a disc is in two registers"))?,
            far: which(text(disc, "far")?.parse()?)?,
            limits: places(disc, "limits")?.try_into().map_err(|_| format!("{FILE}: a disc ends at four limits: left, right, top, bottom"))?,
            code: two(disc, "code")?,
        }))
    }
}

impl Camera {
    fn read(all: &Table) -> Result<Option<Camera>, String> {
        if all.get("camera").is_none() {
            return Ok(None);
        }
        let camera = part(all, "camera")?;
        let turned = rows(camera, "turned")?.into_iter().map(|row| match row.as_slice() {
            [at, turn, more @ ..] if more.len() < 3 => Ok(Turned {
                at: at.as_str().unwrap_or_default().parse()?,
                turn: turn.as_integer().unwrap_or_default() as f64,
                grain: more.first().and_then(Value::as_integer).unwrap_or(1) as f64,
                least: more.get(1).and_then(Value::as_integer).map(|least| least as f64),
            }),
            _ => Err(format!("{FILE}: turned is a list of a place, the steps of a full turn and, if needed, the smallest step and the lowest value")),
        });
        let pairs = rows(camera, "pairs")?.into_iter().map(|row| match row.as_slice() {
            [a, b] => Ok([a.as_str().unwrap_or_default().parse()?, b.as_str().unwrap_or_default().parse()?]),
            _ => Err(format!("{FILE}: pairs is a list of two places each")),
        });
        let squares = if camera.contains_key("squares") { rows(camera, "squares")? } else { Vec::new() };
        let squares = squares.into_iter().map(|row| match row.as_slice() {
            [at, of, size] => Ok(Square { at: at.as_str().unwrap_or_default().parse()?, of: of.as_str().unwrap_or_default().parse()?, size: size.as_integer().filter(|size| *size > 0).ok_or("a square has a size")? as u16 }),
            _ => Err(format!("{FILE}: squares is a list of a place, the place it is counted from and the size of a square")),
        });
        let several = |name: &str| all.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_table);
        let curved = |told: &Table, curve: Curve| -> Result<Curved, String> { Ok(Curved { at: place(told, "at")?, bytes: number(told, "bytes")? as usize, curve }) };
        let sines = several("sines").map(|told| curved(told, Curve::Sine { turn: number(told, "turn")?, one: number(told, "one")? }));
        let waves = several("waves").map(|told| curved(told, Curve::Even));
        Ok(Some(Camera {
            words: places(camera, "words")?,
            turned: turned.collect::<Result<Vec<_>, String>>()?,
            pairs: pairs.collect::<Result<Vec<_>, String>>()?,
            squares: squares.collect::<Result<Vec<_>, String>>()?,
            near: number(camera, "near")?,
            tables: sines.chain(waves).collect::<Result<Vec<_>, _>>()?,
            skip: places(camera, "skip")?,
            moving: several("moving").map(Moving::read).collect::<Result<Vec<_>, _>>()?,
        }))
    }
}

impl Plan {
    pub fn read(game: &Game) -> Result<Option<Plan>, String> {
        let Some(all) = game.data(FILE)? else { return Ok(None) };
        let (draw, edge, face) = (part(&all, "draw")?, part(&all, "edge")?, part(&all, "face")?);
        let dots = numbers(draw, "dots")?;
        let start = numbers(edge, "start")?;
        let ground = part(&all, "ground")?;
        let ground_rows = numbers(ground, "rows")?;
        let border = part(&all, "border")?;
        let side = |name: &str| numbers(border, name).map(|all| all.into_iter().map(|one| one as f32).collect::<Vec<f32>>());
        let mut ends = Vec::new();
        for name in ["from", "to"] {
            for one in list(edge, name)? {
                ends.push(which(one.as_str().unwrap_or_default().parse()?)?);
            }
        }
        Ok(Some(Plan {
            on: all.get("on").map_or(Some(false), Value::as_bool).ok_or_else(|| format!("{FILE}: on is neither true nor false"))?,
            camera: Camera::read(&all)?,
            from: place(draw, "from")?,
            world: place(draw, "world")?,
            done: place(draw, "done")?,
            picture: place(draw, "picture")?,
            dots: match dots.as_slice() {
                [w, h] => (*w as usize, *h as usize),
                _ => return Err(format!("{FILE}: dots are two numbers")),
            },
            borders: [side("left")?, side("right")?, side("top")?, side("bottom")?],
            ground: place(ground, "at")?,
            other: number(draw, "other")? as usize,
            ground_colour: ground.get("colour").and_then(Value::as_integer).ok_or_else(|| format!("{FILE}: the ground has no colour"))? as u8,
            ground_rows: match ground_rows.as_slice() {
                [a, b] => [*a as usize, *b as usize],
                _ => return Err(format!("{FILE}: the ground has two rows, first and last")),
            },
            edge: place(edge, "at")?,
            count: if edge.contains_key("count") { Some(place(edge, "count")?) } else { None },
            ends: ends.try_into().map_err(|_| format!("{FILE}: an edge has four registers"))?,
            start: match start.as_slice() {
                [a, b] => [*a as u16, *b as u16],
                _ => return Err(format!("{FILE}: start is two numbers")),
            },
            face: place(face, "at")?,
            colour: place(face, "colour")?,
            rows: two(face, "rows")?,
            fill: two(face, "code")?,
            disc: Disc::read(&all)?,
        }))
    }
}
