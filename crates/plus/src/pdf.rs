use session::Picture;
use std::path::Path;
use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Foundation::Rect;
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Storage::Streams::{DataReader, IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Win32::System::WinRT::CreateRandomAccessStreamOnFile;

const TO_READ: u32 = 0;
const DOUBLE: f32 = 1.15;

#[derive(Clone, Copy)]
struct Leaf {
    sheet: u32,
    room: Rect,
}

#[derive(Clone)]
pub(crate) struct Paper {
    document: PdfDocument,
    leaves: Vec<Leaf>,
}

fn opened(file: &Path, is_whole: bool) -> windows::core::Result<Paper> {
    let stream: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&HSTRING::from(file), TO_READ)? };
    let document = PdfDocument::LoadFromStreamAsync(&stream)?.join()?;
    let mut leaves = Vec::new();
    for sheet in 0..document.PageCount()? {
        let size = document.GetPage(sheet)?.Size()?;
        let many = if !is_whole && size.Width > size.Height * DOUBLE { 2 } else { 1 };
        let wide = size.Width / many as f32;
        leaves.extend((0..many).map(|half| Leaf { sheet, room: Rect { X: wide * half as f32, Y: 0.0, Width: wide, Height: size.Height } }));
    }
    Ok(Paper { document, leaves })
}

fn drawn(document: &PdfDocument, leaf: Leaf, wide: u32) -> windows::core::Result<Vec<u8>> {
    let page = document.GetPage(leaf.sheet)?;
    let how = PdfPageRenderOptions::new()?;
    how.SetSourceRect(leaf.room)?;
    how.SetDestinationWidth(wide)?;
    how.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
    let to = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&to, &how)?.join()?;
    page.Close()?;
    let mut bytes = vec![0; to.Size()? as usize];
    let reader = DataReader::CreateDataReader(&to.GetInputStreamAt(0)?)?;
    reader.LoadAsync(bytes.len() as u32)?.join()?;
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn dots(file: &[u8]) -> Option<Picture> {
    let number = |at: usize| Some(i32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
    let (from, width, height) = (number(10)? as usize, number(18)? as usize, number(22)?);
    let each = usize::from(*file.get(28)?) / 8;
    let high = height.unsigned_abs() as usize;
    if width == 0 || high == 0 || !(3..=4).contains(&each) {
        return None;
    }
    let line = (width * each).next_multiple_of(4);
    let rows = file.get(from..from + line * high)?;
    let mut pixels = Vec::with_capacity(width * high);
    for row in 0..high {
        let row = if height > 0 { high - 1 - row } else { row };
        let own = &rows[row * line..][..width * each];
        pixels.extend(own.chunks_exact(each).map(|dot| u32::from_le_bytes([dot[0], dot[1], dot[2], 0])));
    }
    Some(Picture { width, height: high, pixels })
}

impl Paper {
    pub fn open(file: &Path, is_whole: bool) -> Result<Self, String> {
        opened(file, is_whole).map_err(|why| format!("{} cannot be opened: {why}", file.display()))
    }

    pub fn pages(&self) -> usize {
        self.leaves.len()
    }

    pub fn shape(&self) -> Option<(usize, usize)> {
        let room = self.leaves.get(self.leaves.len() / 2)?.room;
        Some((room.Width as usize, room.Height as usize)).filter(|&(wide, high)| wide > 0 && high > 0)
    }

    pub fn picture(&self, page: usize, wide: usize) -> Result<Picture, String> {
        let leaf = *self.leaves.get(page).ok_or("there is no such page")?;
        let file = drawn(&self.document, leaf, wide as u32).map_err(|why| format!("page {} cannot be drawn: {why}", page + 1))?;
        dots(&file).ok_or_else(|| format!("page {} came back empty", page + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_of(drawings: &[&str]) -> String {
        let kids: String = (0..drawings.len()).map(|page| format!("{} 0 R ", 3 + page * 2)).collect();
        let mut parts = vec!["<</Type/Catalog/Pages 2 0 R>>".to_string(), format!("<</Type/Pages/Kids[{kids}]/Count {}>>", drawings.len())];
        for (page, drawing) in drawings.iter().enumerate() {
            parts.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Resources<<>>/Contents {} 0 R>>", 4 + page * 2));
            parts.push(format!("<</Length {}>>stream\n{drawing}\nendstream", drawing.len()));
        }
        let (mut file, mut places) = ("%PDF-1.4\n".to_string(), String::new());
        for (at, part) in parts.iter().enumerate() {
            places += &format!("{:010} 00000 n \n", file.len());
            file += &format!("{} 0 obj\n{part}\nendobj\n", at + 1);
        }
        let (all, table) = (parts.len() + 1, file.len());
        file + &format!("xref\n0 {all}\n0000000000 65535 f \n{places}trailer<</Size {all}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n")
    }

    fn with_file(name: &str, text: &str, check: impl Fn(&Path)) {
        let file = std::env::temp_dir().join(format!("plus-{}-{name}.pdf", std::process::id()));
        std::fs::write(&file, text).unwrap();
        check(&file);
        std::fs::remove_file(&file).unwrap();
    }

    fn dot(picture: &Picture, x: usize, y: usize) -> u32 {
        picture.pixels[y * picture.height / 100 * picture.width + x * picture.width / 200]
    }

    const TWO: [&str; 2] = ["0 0 0 rg 0 0 100 100 re f", "1 0 0 rg 0 50 200 50 re f"];

    #[test]
    fn a_double_sheet_is_two_pages() {
        with_file("double", &file_of(&TWO), |file| {
            let paper = Paper::open(file, false).unwrap();
            assert_eq!((paper.pages(), paper.shape().map(|(wide, high)| wide * 100 / high)), (4, Some(100)));
            let all: Vec<_> = (0..4).map(|page| paper.picture(page, 400).unwrap()).collect();
            assert!(all.iter().all(|page| page.width >= 400 && page.width.abs_diff(page.height) <= 1));
            let seen: Vec<_> = all.iter().map(|page| (dot(page, 5, 25), dot(page, 195, 25), dot(page, 100, 75))).collect();
            assert_eq!(seen, [(0, 0, 0), (0xFFFFFF, 0xFFFFFF, 0xFFFFFF), (0xFF0000, 0xFF0000, 0xFFFFFF), (0xFF0000, 0xFF0000, 0xFFFFFF)]);
        });
    }

    #[test]
    fn pages_come_out_as_they_were_drawn() {
        with_file("pages", &file_of(&TWO), |file| {
            let paper = Paper::open(file, true).unwrap();
            assert_eq!((paper.pages(), paper.shape().map(|(wide, high)| wide / high)), (2, Some(2)));
            let (first, second) = (paper.picture(0, 400).unwrap(), paper.picture(1, 400).unwrap());
            assert!(first.width >= 400 && first.width.abs_diff(first.height * 2) <= 2);
            assert_eq!((dot(&first, 50, 50), dot(&first, 150, 50)), (0, 0xFFFFFF));
            assert_eq!((dot(&second, 50, 25), dot(&second, 50, 75)), (0xFF0000, 0xFFFFFF));
            assert!(paper.picture(2, 400).is_err());
        });
    }

    #[test]
    fn what_is_no_manual_says_so() {
        with_file("none", "a letter", |file| assert!(Paper::open(file, false).is_err_and(|why| why.contains("cannot be opened"))));
        assert!(Paper::open(Path::new("nowhere.pdf"), false).is_err());
    }
}
