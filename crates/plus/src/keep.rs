use crate::page::{size_of_room, Page};
use session::Picture;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows_sys::Win32::Foundation::RECT;

fn free_name(folder: &Path, name: &str) -> PathBuf {
    let numbered = |number: usize| folder.join(if number == 1 { format!("{name}.png") } else { format!("{name} ({number}).png") });
    (1..).map(numbered).find(|file| !file.exists()).unwrap_or_else(|| numbered(1))
}

fn cut(picture: &Picture, room: &RECT) -> Picture {
    let (left, top) = (room.left.max(0) as usize, room.top.max(0) as usize);
    let (wide, high) = size_of_room(room);
    let (width, height) = ((wide.max(0) as usize).min(picture.width.saturating_sub(left)), (high.max(0) as usize).min(picture.height.saturating_sub(top)));
    let pixels = picture.pixels.chunks_exact(picture.width.max(1)).skip(top).take(height).flat_map(|row| row[left..left + width].iter().copied()).collect();
    Picture { width, height, pixels }
}

fn write(file: &Path, picture: &Picture) -> Result<(), String> {
    let out = BufWriter::new(File::create(file).map_err(|e| e.to_string())?);
    let mut to = png::Encoder::new(out, picture.width as u32, picture.height as u32);
    to.set_color(png::ColorType::Rgb);
    to.set_depth(png::BitDepth::Eight);
    let dots: Vec<u8> = picture.pixels.iter().flat_map(|dot| [(dot >> 16) as u8, (dot >> 8) as u8, *dot as u8]).collect();
    to.write_header().and_then(|mut to| to.write_image_data(&dots)).map_err(|e| e.to_string())
}

impl Page {
    pub(crate) fn saves_picture(&mut self) {
        let (Some(canvas), Some(room), Some(player)) = (self.shown_canvas(), self.atlas.sheet, self.guide.kept.parent()) else { return };
        let folder = player.join("maps");
        let file = free_name(&folder, &format!("Level {}", self.level_shown()));
        let done = std::fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|()| write(&file, &cut(&canvas.picture(), &room)));
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let told = match done {
            Ok(()) => format!("Saved as \"{name}\" in the folder Player, maps"),
            Err(why) => format!("The picture could not be saved: {why}"),
        };
        println!("{told}");
        self.atlas.told = Some((told, Instant::now()));
        self.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_map_is_the_cut_and_never_replaces_another() {
        let folder = std::env::temp_dir().join(format!("plus-maps-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let picture = Picture { width: 4, height: 3, pixels: (0..12).collect() };
        let part = cut(&picture, &RECT { left: 1, top: 1, right: 3, bottom: 9 });
        assert_eq!((part.width, part.height, part.pixels.clone()), (2, 2, vec![5, 6, 9, 10]));
        let first = free_name(&folder, "Level 1");
        write(&first, &part).unwrap();
        assert_eq!(free_name(&folder, "Level 1").file_name().unwrap(), "Level 1 (2).png");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
