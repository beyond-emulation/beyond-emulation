use crate::store::write;
use session::Picture;
use std::path::Path;

pub fn keep_picture(path: &Path, picture: &Picture) -> Result<(), String> {
    let mut data = Vec::new();
    let mut maker = png::Encoder::new(&mut data, picture.width as u32, picture.height as u32);
    maker.set_color(png::ColorType::Rgb);
    maker.set_depth(png::BitDepth::Eight);
    let dots: Vec<u8> = picture.pixels.iter().flat_map(|dot| [(dot >> 16) as u8, (dot >> 8) as u8, *dot as u8]).collect();
    let cannot = |e: png::EncodingError| format!("{}: {e}", path.display());
    let mut file = maker.write_header().map_err(cannot)?;
    file.write_image_data(&dots).map_err(cannot)?;
    file.finish().map_err(cannot)?;
    write(path, &data)
}
