//! Finding the game data: the Remastered Collection's classic Tiberian Dawn
//! folder, `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`.
//!
//! In order: a path given on the command line, then `RUSTYDAWN_TD_DATA`, then
//! the Steam libraries in their usual places (Linux native, snap and Flatpak;
//! macOS; Windows), including any extra library folders Steam lists in
//! `steamapps/libraryfolders.vdf`; then a `CnCRemastered` folder in the home
//! folder (a Mac's Steam won't install the game, but SteamCMD can put its
//! files there), and Windows programs' folders inside CrossOver or Whisky.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// The environment variable naming the data folder.
pub const DATA_ENV: &str = "RUSTYDAWN_TD_DATA";

/// From a Steam library to the classic Tiberian Dawn data.
const IN_LIBRARY: &str = "steamapps/common/CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN";

/// The data folder: `explicit` if given (as clap passes `--data`, which may
/// also come from the environment variable), else the environment variable,
/// else the first Steam library that has it.
pub fn locate_data(explicit: Option<&Path>) -> Result<PathBuf> {
    // An empty path (such as an empty environment variable) counts as none.
    if let Some(dir) = explicit.filter(|d| !d.as_os_str().is_empty()) {
        return Ok(dir.to_path_buf());
    }
    if let Some(dir) = std::env::var_os(DATA_ENV).filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let libraries = steam_libraries();
    for library in &libraries {
        let dir = library.join(IN_LIBRARY);
        if is_data(&dir) {
            return Ok(dir);
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Some(dir) = other_copy(&home)
    {
        return Ok(dir);
    }
    let looked: Vec<String> = libraries.iter().map(|l| l.display().to_string()).collect();
    bail!(
        "couldn't find the C&C Remastered Collection's data; looked in the Steam \
         libraries [{}]. Say where it is with --data or {DATA_ENV} (the folder \
         .../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN)",
        looked.join(", ")
    )
}

/// The data folder in a folder someone picked: that folder itself, the
/// Remastered Collection's or any on the way down, one of the discs' folders,
/// or a folder of MIX archives.
pub fn data_within(picked: &Path) -> Option<PathBuf> {
    let down = [
        "",
        "TIBERIAN_DAWN",
        "CNCDATA/TIBERIAN_DAWN",
        "Data/CNCDATA/TIBERIAN_DAWN",
        "CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN",
    ];
    if let Some(dir) = down.iter().map(|d| picked.join(d)).find(|d| is_data(d)) {
        return Some(dir);
    }
    if let Some(up) = picked.parent().filter(|up| is_data(up)) {
        return Some(up.to_path_buf());
    }
    let has_mix = std::fs::read_dir(picked)
        .ok()?
        .filter_map(Result::ok)
        .any(|e| e.file_name().eq_ignore_ascii_case("CONQUER.MIX"));
    has_mix.then(|| picked.to_path_buf())
}

/// Whether `dir` looks like the classic Tiberian Dawn data folder.
fn is_data(dir: &Path) -> bool {
    dir.join("CD1").is_dir()
}

/// Steam's own folders where they usually are, then every library each one's
/// `libraryfolders.vdf` lists, without repeats.
fn steam_libraries() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join("snap/steam/common/.local/share/Steam"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        roots.push(home.join("Library/Application Support/Steam"));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = std::env::var_os(var) {
            roots.push(PathBuf::from(dir).join("Steam"));
        }
    }
    let mut libraries: Vec<PathBuf> = Vec::new();
    let mut add = |path: PathBuf| {
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if path.is_dir()
            && !libraries
                .iter()
                .any(|l| l.canonicalize().unwrap_or_else(|_| l.clone()) == key)
        {
            libraries.push(path);
        }
    };
    for root in roots {
        add(root.clone());
        let vdf = root.join("steamapps/libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(vdf) {
            for path in library_paths(&text) {
                add(path);
            }
        }
    }
    libraries
}

/// The game outside Steam's own folders, under someone's home folder.
fn other_copy(home: &Path) -> Option<PathBuf> {
    if let Some(dir) = data_within(&home.join("CnCRemastered")) {
        return Some(dir);
    }
    let bottles = [
        "Library/Application Support/CrossOver/Bottles",
        "Library/Containers/com.isaacmarovitz.Whisky/Bottles",
    ];
    let installs = [
        "Program Files (x86)/Steam/steamapps/common/CnCRemastered",
        "Program Files/EA Games/Command and Conquer Remastered Collection",
    ];
    let mut drives: Vec<PathBuf> = bottles
        .iter()
        .filter_map(|b| std::fs::read_dir(home.join(b)).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|bottle| bottle.path().join("drive_c"))
        .collect();
    drives.sort();
    drives
        .iter()
        .flat_map(|c| installs.iter().map(move |i| c.join(i)))
        .find_map(|dir| data_within(&dir))
}

/// The `"path"` values in a `libraryfolders.vdf`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "path").then(|| quoted.next()).flatten()
        })
        // VDF escapes backslashes (Windows paths).
        .map(|p| PathBuf::from(p.replace("\\\\", "\\")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_is_found_from_the_folder_picked() {
        let root = std::env::temp_dir().join(format!("rustydawn-pick-{}", std::process::id()));
        let data = root.join("CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN");
        std::fs::create_dir_all(data.join("CD1")).unwrap();
        let old = root.join("old");
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(data_within(&old), None);
        std::fs::write(old.join("conquer.mix"), b"").unwrap();
        for picked in [
            root.clone(),
            root.join("CnCRemastered"),
            root.join("CnCRemastered/Data"),
            data.clone(),
            data.join("CD1"),
        ] {
            let found = data_within(&picked).map(|d| d.canonicalize().unwrap());
            assert_eq!(
                found,
                Some(data.canonicalize().unwrap()),
                "{}",
                picked.display()
            );
        }
        assert_eq!(data_within(&old), Some(old.clone()));
        assert_eq!(data_within(&root.join("nowhere")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn copies_outside_steam_are_found() {
        let home = std::env::temp_dir().join(format!("rustydawn-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(other_copy(&home), None);
        let data = "Data/CNCDATA/TIBERIAN_DAWN";
        let bottle = home
            .join("Library/Application Support/CrossOver/Bottles/Steam/drive_c")
            .join("Program Files (x86)/Steam/steamapps/common/CnCRemastered")
            .join(data);
        std::fs::create_dir_all(bottle.join("CD1")).unwrap();
        assert_eq!(other_copy(&home), Some(bottle));
        let plain = home.join("CnCRemastered").join(data);
        std::fs::create_dir_all(plain.join("CD1")).unwrap();
        assert_eq!(other_copy(&home), Some(plain));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn reads_library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\
                   \t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\\\\Steam\"\n\t}\n}\n";
        assert_eq!(
            library_paths(vdf),
            [
                PathBuf::from("/home/me/.local/share/Steam"),
                PathBuf::from("D:\\Games\\Steam")
            ]
        );
    }

    #[test]
    fn an_explicit_folder_wins() {
        let dir = Path::new("/somewhere");
        assert_eq!(locate_data(Some(dir)).unwrap(), dir);
    }
}
