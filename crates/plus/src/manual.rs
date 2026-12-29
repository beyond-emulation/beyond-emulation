use crate::pdf::Paper;
use game::Game;
use serde::Deserialize;
use session::Picture;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::Win32::Graphics::GdiPlus::{
    BitmapData, GdipBitmapLockBits, GdipBitmapUnlockBits, GdipCreateBitmapFromFile, GdipDisposeImage, GdipGetImageHeight, GdipGetImageWidth, GdiplusStartup,
    GdiplusStartupInput, GpBitmap, ImageLockModeRead, Rect,
};

const KINDS: [&str; 3] = ["jpg", "jpeg", "png"];
const PLAIN: i32 = 0x22009;
const STEP: usize = 400;
const WIDEST: usize = 2400;

#[derive(Clone, Default, Deserialize)]
#[serde(try_from = "toml::Value")]
pub struct Manual(pub Vec<Booklet>);

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Booklet {
    pub(crate) file: String,
    pub label: String,
    #[serde(default)]
    before: usize,
    #[serde(default)]
    whole: bool,
    pub chapters: Vec<(String, usize)>,
    #[serde(skip)]
    pictures: Vec<PathBuf>,
    #[serde(skip)]
    paper: Option<Paper>,
    #[serde(skip)]
    is_spoiled: bool,
}

fn pictures(folder: &Path) -> Vec<PathBuf> {
    let is_picture = |path: &PathBuf| path.extension().is_some_and(|kind| KINDS.iter().any(|known| kind.eq_ignore_ascii_case(known)));
    let mut all: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(is_picture).collect();
    all.sort_by_key(|path| (path.as_os_str().len(), path.clone()));
    all
}

fn started() -> Result<(), String> {
    static DONE: OnceLock<i32> = OnceLock::new();
    let code = *DONE.get_or_init(|| {
        let how = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        unsafe { GdiplusStartup(&mut 0, &how, null_mut()) }
    });
    if code == 0 { Ok(()) } else { Err(format!("Windows cannot open pictures ({code})")) }
}

unsafe fn copied(bitmap: *mut GpBitmap) -> Result<Picture, i32> {
    let done = |code: i32| if code == 0 { Ok(()) } else { Err(code) };
    let (mut width, mut height) = (0, 0);
    done(GdipGetImageWidth(bitmap.cast(), &mut width))?;
    done(GdipGetImageHeight(bitmap.cast(), &mut height))?;
    let whole = Rect { X: 0, Y: 0, Width: width as i32, Height: height as i32 };
    let mut data = BitmapData { Width: 0, Height: 0, Stride: 0, PixelFormat: 0, Scan0: null_mut(), Reserved: 0 };
    done(GdipBitmapLockBits(bitmap, &whole, ImageLockModeRead as u32, PLAIN, &mut data))?;
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for row in 0..height as isize {
        let from = data.Scan0.cast::<u8>().offset(row * data.Stride as isize).cast::<u32>();
        pixels.extend_from_slice(std::slice::from_raw_parts(from, width as usize));
    }
    GdipBitmapUnlockBits(bitmap, &mut data);
    Ok(Picture { width: width as usize, height: height as usize, pixels })
}

impl TryFrom<toml::Value> for Manual {
    type Error = toml::de::Error;
    fn try_from(told: toml::Value) -> Result<Self, Self::Error> {
        let all = match told {
            toml::Value::Array(all) => all,
            one => vec![one],
        };
        all.into_iter().map(toml::Value::try_into).collect::<Result<_, _>>().map(Self)
    }
}

impl Manual {
    pub fn find(&mut self, game: &Game) {
        self.0.iter_mut().for_each(|booklet| booklet.find(game));
    }

    pub fn has_pages(&self) -> bool {
        self.0.iter().any(|booklet| booklet.pages() > 0)
    }

    pub(crate) fn there(&self) -> impl Iterator<Item = (usize, &Booklet)> {
        self.0.iter().enumerate().filter(|(_, booklet)| booklet.is_there())
    }

    pub(crate) fn is_shelf(&self) -> bool {
        self.there().nth(1).is_some()
    }

    pub fn missing(&self, which: usize) -> String {
        let booklet = self.0.get(which);
        let name = booklet.map(|booklet| booklet.label.as_str()).filter(|name| !name.is_empty()).unwrap_or("The original manual");
        match booklet {
            Some(Booklet { is_spoiled: true, file, .. }) => format!("{name} could not be opened: Windows cannot read the file {file}"),
            _ if self.0.len() > 1 => "The original booklets are not included with this copy of the game".into(),
            _ => format!("{name} is not included with this copy of the game"),
        }
    }

    pub(crate) fn named(&self, label: &str) -> Option<usize> {
        self.0.iter().position(|booklet| label.is_empty() || booklet.label == label)
    }

    pub(crate) fn opens_with(&self, file: &str) -> usize {
        let known = self.there().find(|(_, booklet)| booklet.file == file).or_else(|| self.there().next());
        known.map_or(0, |(which, _)| which)
    }

    pub(crate) fn chapter(&self, mut at: usize) -> Option<(usize, usize)> {
        for (which, booklet) in self.0.iter().enumerate() {
            if at < booklet.chapters.len() {
                return Some((which, at));
            }
            at -= booklet.chapters.len();
        }
        None
    }

    pub(crate) fn called(&self, which: usize, page: usize) -> Option<String> {
        let booklet = self.0.get(which).filter(|booklet| page < booklet.pages())?;
        let page = booklet.printed(page)?;
        Some(if self.is_shelf() { format!("{}, page {page}", booklet.label) } else { format!("page {page}") })
    }

    pub(crate) fn leaf_called(&self, name: &str) -> Option<(usize, usize)> {
        let (label, number) = name.rsplit_once("page ")?;
        let (label, number) = (label.trim_end_matches([',', ' ']), number.trim_end_matches(['.', ' ']).parse().ok()?);
        let mut there = self.there();
        let (which, booklet) = if self.is_shelf() { there.find(|(_, booklet)| booklet.label.eq_ignore_ascii_case(label))? } else { there.next()? };
        (number > 0 && booklet.has(number)).then(|| (which, booklet.leaf_of(number)))
    }
}

impl Booklet {
    fn find(&mut self, game: &Game) {
        let files: Vec<_> = game.folder.ancestors().step_by(2).take(2).map(|root| root.join(&self.file)).collect();
        self.pictures = files.iter().map(|file| pictures(&file.with_extension(""))).find(|all| !all.is_empty()).unwrap_or_default();
        if !self.pictures.is_empty() {
            return;
        }
        for file in files.iter().filter(|file| file.is_file()) {
            match Paper::open(file, self.whole) {
                Ok(paper) => {
                    println!("{} comes from {}, {} pages", self.label, file.display(), paper.pages());
                    (self.paper, self.is_spoiled) = (Some(paper), false);
                    return;
                }
                Err(why) => {
                    eprintln!("{why}");
                    self.is_spoiled = true;
                }
            }
        }
    }

    pub fn is_there(&self) -> bool {
        self.is_spoiled || self.pages() > 0
    }

    pub(crate) fn shape(&self) -> Option<(usize, usize)> {
        self.paper.as_ref()?.shape()
    }

    pub(crate) fn drawn_for(&self, wide: i32) -> usize {
        if self.paper.is_some() { (wide.max(1) as usize).next_multiple_of(STEP).min(WIDEST) } else { 0 }
    }

    pub(crate) fn has(&self, printed: usize) -> bool {
        printed + self.before <= self.pages()
    }

    pub(crate) fn printed(&self, page: usize) -> Option<usize> {
        (page + 1).checked_sub(self.before).filter(|&page| page > 0)
    }

    pub(crate) fn leaf_of(&self, printed: usize) -> usize {
        (printed + self.before).clamp(1, self.pages().max(1)) - 1
    }

    pub fn pages(&self) -> usize {
        self.paper.as_ref().map_or(self.pictures.len(), Paper::pages)
    }

    pub(crate) fn page_of(&self, chapter: usize) -> usize {
        self.leaf_of(self.chapters.get(chapter).map_or(1, |(_, page)| *page))
    }

    pub(crate) fn chapter_at(&self, page: usize) -> usize {
        (0..self.chapters.len()).rev().find(|&chapter| self.page_of(chapter) <= page).unwrap_or(0)
    }

    pub(crate) fn picture(&self, page: usize, wide: usize) -> Result<Picture, String> {
        if let Some(paper) = &self.paper {
            return paper.picture(page, wide);
        }
        started()?;
        let path = self.pictures.get(page).ok_or("there is no such page")?;
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut bitmap = null_mut();
        let made = unsafe {
            match GdipCreateBitmapFromFile(name.as_ptr(), &mut bitmap) {
                0 => copied(bitmap),
                code => Err(code),
            }
        };
        if !bitmap.is_null() {
            unsafe { GdipDisposeImage(bitmap.cast()) };
        }
        made.map_err(|code| format!("{} cannot be opened ({code})", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_by_the_name_it_is_called() {
        let booklet = |label: &str, before, pages| Booklet { label: label.into(), before, pictures: vec![PathBuf::new(); pages], ..Booklet::default() };
        let shelf = Manual(vec![booklet("Rule book", 3, 30), booklet("Clue book", 3, 60)]);
        let alone = Manual(vec![booklet("The 1991 manual", 1, 20)]);
        assert_eq!(shelf.called(1, 7).as_deref(), Some("Clue book, page 5"));
        for (manual, name, leaf) in [
            (&shelf, "Clue book, page 5", Some((1, 7))),
            (&shelf, "clue book, page 5.", Some((1, 7))),
            (&shelf, "Clue book, page 58", None),
            (&shelf, "Clue book, page 0", None),
            (&shelf, "Journal, page 5", None),
            (&shelf, "page 5", None),
            (&alone, "page 5", Some((0, 5))),
            (&alone, "The 1991 manual, page 19", Some((0, 19))),
            (&alone, "the last page", None),
        ] {
            assert_eq!(manual.leaf_called(name), leaf, "{name}");
        }
    }
}
