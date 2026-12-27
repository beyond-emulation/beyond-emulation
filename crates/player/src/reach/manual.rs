use super::*;
use std::process::{Command, Stdio};

fn matching(dir: &Path, game: &Game, local: bool) -> Result<Vec<PathBuf>> {
    let mut matches = vec![];
    let title = game.title.to_lowercase();
    if !dir.is_dir() {
        return Ok(matches);
    }
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("pdf"))
        {
            continue;
        }
        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let short = stem.split_once(" (").map_or(stem.as_str(), |(s, _)| s);
        if short == title || (local && (stem.starts_with("manual") || stem == "guide")) {
            matches.push(path);
        }
    }
    Ok(matches)
}

pub fn find(game: &Game) -> Result<Option<PathBuf>> {
    if let Some(file) = std::env::var_os("PORTKIT_MANUAL") {
        let file = PathBuf::from(file);
        if !file.is_file()
            || file
                .extension()
                .is_none_or(|s| !s.eq_ignore_ascii_case("pdf"))
        {
            return Err("PORTKIT_MANUAL must point to a PDF".into());
        }
        return Ok(Some(file));
    }
    let mut files = matching(&game.folder, game, true)?;
    files.extend(matching(&game.files, game, true)?);
    if files.is_empty() {
        if let Some(dir) = std::env::var_os("PORTKIT_MANUALS") {
            files = matching(Path::new(&dir), game, false)?;
        }
    }
    if files.len() > 1 {
        return Err("several manuals match, select one with PORTKIT_MANUAL".into());
    }
    Ok(files.pop())
}

pub fn render(file: &Path, folder: &Path, words: &str) -> Result<Vec<(u32, PathBuf)>> {
    let numbers = words
        .split_whitespace()
        .map(|word| {
            word.parse::<u32>()
                .ok()
                .filter(|p| (1..=5000).contains(p))
                .ok_or_else(|| "invalid PDF page number".to_string())
        })
        .collect::<Result<Vec<_>>>()?;
    if !(1..=4).contains(&numbers.len()) {
        return Err("request 1 to 4 PDF pages".into());
    }
    let mut pages = vec![];
    for page in numbers {
        let name = format!("manual-{page:04}.png");
        let pic = folder.join(&name);
        if !pic.is_file() {
            let binary = std::env::var_os("PORTKIT_GS").unwrap_or_else(|| {
                if cfg!(windows) {
                    "gswin64c".into()
                } else {
                    "gs".into()
                }
            });
            let mut cmd = Command::new(binary);
            cmd.current_dir(folder)
                .args([
                    "-q",
                    "-dSAFER",
                    "-dBATCH",
                    "-dNOPAUSE",
                    "-sDEVICE=png16m",
                    "-dUseCropBox",
                    "-r135",
                    "-dTextAlphaBits=4",
                    "-dGraphicsAlphaBits=4",
                ])
                .arg(format!("-dFirstPage={page}"))
                .arg(format!("-dLastPage={page}"))
                .arg(format!("-sOutputFile={name}"))
                .arg("-f")
                .arg(std::path::absolute(file).map_err(|e| e.to_string())?)
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let result = cmd
                .status()
                .map_err(|e| format!("PDF reader launch failed: {e}"))?;
            if !result.success() {
                return Err(format!("PDF reader {result}"));
            }
        }
        if pic.is_file() {
            pages.push((page, pic));
        }
    }
    Ok(pages)
}
