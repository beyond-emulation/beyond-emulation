use std::path::{Path, PathBuf};

const STORE: &str = "./store";

fn beside_the_tool(name: &str) -> Option<PathBuf> {
    let place = std::env::current_exe().ok()?.parent()?.join(name);
    place.is_dir().then_some(place)
}

pub fn store() -> PathBuf {
    std::env::var_os("PORTKIT_STORE").map(PathBuf::from).or_else(|| beside_the_tool("store")).unwrap_or_else(|| STORE.into())
}

pub fn games() -> Result<PathBuf, String> {
    if let Some(told) = std::env::var_os("PORTKIT_GAMES") {
        return Ok(told.into());
    }
    if let Some(beside) = beside_the_tool("games") {
        return Ok(beside);
    }
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let above = here.ancestors().flat_map(|folder| [folder.join("kit/games"), folder.join("games")]);
    above.into_iter().find(|folder| folder.is_dir()).ok_or(format!("no folder games above {}: name it in PORTKIT_GAMES", here.display()))
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

pub fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(cannot)?;
    let mut half = path.as_os_str().to_owned();
    half.push(format!(".{}", std::process::id()));
    std::fs::write(&half, data).map_err(cannot)?;
    std::fs::rename(&half, path).map_err(cannot)
}
