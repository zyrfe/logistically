//! The player's saved games on disk: where they are kept, what there is, and writing and
//! reading one. What is in a saved game is the simulation's business
//! (`save.rs` in `logistically_sim`); this only puts in front of it where the camera was looking.
//!
//! Autosaves are kept in a folder of their own inside the player's, a few at a time, each
//! new one written over the oldest.
use logistically_sim::{SaveError, SaveHeader, Simulation, read_header};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// How many autosaves are kept.
pub const AUTOSAVES: usize = 3;
/// The longest name a saved game may have, in letters.
pub const LONGEST_NAME: usize = 40;
const EXTENSION: &str = "save";
const AUTOSAVE_FOLDER: &str = "autosaves";
/// What a file begins with when it says where the camera was looking. A file that begins
/// otherwise is a simulation's save with nothing in front of it.
const VIEW_MARK: &[u8; 8] = b"LGVIEW1\n";

/// Where the camera looked: the point on the map, then distance, yaw and pitch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub focus: [f32; 3],
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
}

/// A file in the saves folder.
#[derive(Clone, Debug)]
pub struct Listed {
    pub name: String,
    pub path: PathBuf,
    pub when: SystemTime,
    /// What it holds, or why it cannot be loaded, in words for the player.
    pub header: Result<SaveHeader, String>,
}

/// What writing a game took.
#[derive(Clone, Copy, Debug)]
pub struct Written {
    pub took: Duration,
    pub bytes: u64,
}

/// The folder for the player's saves on this machine.
pub fn usual_folder() -> PathBuf {
    folder_on(std::env::consts::OS, |name| std::env::var_os(name).filter(|value| !value.is_empty()))
}

fn folder_on(os: &str, var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let home = || PathBuf::from(var("HOME").unwrap_or_else(|| ".".into()));
    let base = match os {
        "macos" => home().join("Library").join("Application Support"),
        "windows" => var("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from),
        _ => var("XDG_DATA_HOME").map_or_else(|| home().join(".local").join("share"), PathBuf::from),
    };
    base.join("Logistically").join("saves")
}

/// Whether a letter may be in a saved game's name: what every system takes in a file's
/// name, and the game's typeface can show.
pub fn may_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || " -_'.,&()".contains(letter)
}

/// A name as typed, made fit to be a file's; nothing if there is nothing left of it.
pub fn tidy_name(typed: &str) -> Option<String> {
    let name: String = typed.chars().filter(|c| may_name(*c)).take(LONGEST_NAME).collect();
    // Windows takes no name that ends in a stop, and a leading one hides a file elsewhere.
    let name = name.trim_matches([' ', '.']).to_string();
    // Names that Windows keeps for devices, whatever follows the first stop.
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let numbered = |of: &str| stem.strip_prefix(of).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT");
    (!name.is_empty() && !device).then_some(name)
}

/// The file a player's own save of this name is kept in.
pub fn path_of(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.{EXTENSION}"))
}

/// The name a file is listed by.
pub fn name_of(path: &Path) -> String {
    path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Every saved game there is, the player's own and the autosaves, newest first. A folder
/// that is not there yet holds none.
pub fn list(folder: &Path) -> Vec<Listed> {
    let mut found = Vec::new();
    for place in [folder.to_path_buf(), folder.join(AUTOSAVE_FOLDER)] {
        for entry in std::fs::read_dir(place).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != EXTENSION) {
                continue;
            }
            let when = entry.metadata().and_then(|file| file.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            let header = open(&path).and_then(|(mut file, _)| read_header(&mut file)).map_err(|why| why.to_string());
            found.push(Listed { name: name_of(&path), path, when, header });
        }
    }
    found.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.name.cmp(&b.name)));
    found
}

/// A saved game's file, read up to where the simulation's part begins.
fn open(path: &Path) -> Result<(BufReader<File>, Option<View>), SaveError> {
    let mut file = BufReader::new(File::open(path)?);
    let mut front = [0u8; VIEW_MARK.len() + 24];
    let marked = file.read_exact(&mut front).is_ok() && front.starts_with(VIEW_MARK);
    if !marked {
        file.seek(SeekFrom::Start(0))?;
        return Ok((file, None));
    }
    let number = |i: usize| {
        let at = VIEW_MARK.len() + i * 4;
        f32::from_le_bytes([front[at], front[at + 1], front[at + 2], front[at + 3]])
    };
    let view = View { focus: [number(0), number(1), number(2)], distance: number(3), yaw: number(4), pitch: number(5) };
    let sound = [view.distance, view.yaw, view.pitch].iter().chain(&view.focus).all(|n| n.is_finite());
    Ok((file, sound.then_some(view)))
}

/// Reads a saved game. It takes a while: not for the thread that draws.
pub fn read(path: &Path) -> Result<(Simulation, Option<View>), SaveError> {
    let (mut file, view) = open(path)?;
    Ok((Simulation::load(&mut file)?, view))
}

/// Writes a game to a file, whole or not at all: whatever was there before stays until
/// the new one is complete.
pub fn write(path: &Path, game: &Simulation, view: Option<View>) -> Result<Written, SaveError> {
    let began = std::time::Instant::now();
    let mut bytes = Vec::new();
    if let Some(View { focus: [x, y, z], distance, yaw, pitch }) = view {
        bytes.extend_from_slice(VIEW_MARK);
        for number in [x, y, z, distance, yaw, pitch] {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
    }
    game.save(&mut bytes)?;
    put(path, &bytes)?;
    Ok(Written { took: began.elapsed(), bytes: bytes.len() as u64 })
}

/// Writes a file whole or not at all, making its folder if need be.
pub fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    let written = File::create(&part).and_then(|mut file| file.write_all(bytes)).and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// Writes an autosave over the oldest, once there are as many as are kept.
pub fn autosave(folder: &Path, game: &Simulation, view: Option<View>) -> Result<Written, SaveError> {
    write(&next_autosave(folder), game, view)
}

fn next_autosave(folder: &Path) -> PathBuf {
    let place = folder.join(AUTOSAVE_FOLDER);
    (1..=AUTOSAVES)
        .map(|n| path_of(&place, &format!("Autosave {n}")))
        .min_by_key(|path| std::fs::metadata(path).and_then(|file| file.modified()).unwrap_or(SystemTime::UNIX_EPOCH))
        .unwrap_or_else(|| path_of(&place, "Autosave"))
}

/// How long ago something was, in words.
pub fn ago(when: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(when).map_or(0, |gone| gone.as_secs());
    let some = |n: u64, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "just now".into(),
        60..3600 => some(seconds / 60, "minute"),
        3600..86_400 => some(seconds / 3600, "hour"),
        _ => some(seconds / 86_400, "day"),
    }
}

/// A size in the largest unit that reads well.
pub fn size_words(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} kB", bytes.div_ceil(1000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, empty at first and gone at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let folder = std::env::temp_dir().join(format!("logistically-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Scratch(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn each_system_has_its_own_folder() {
        let var = |name: &str| match name {
            "HOME" => Some(OsString::from("/home/someone")),
            "APPDATA" => Some(OsString::from("roaming")),
            _ => None,
        };
        let home = Path::new("/home/someone");
        assert_eq!(folder_on("macos", var), home.join("Library/Application Support/Logistically/saves"));
        assert_eq!(folder_on("windows", var), Path::new("roaming").join("Logistically").join("saves"));
        assert_eq!(folder_on("linux", var), home.join(".local/share/Logistically/saves"));
        let moved = |name: &str| (name == "XDG_DATA_HOME").then(|| OsString::from("/data"));
        assert_eq!(folder_on("linux", moved), Path::new("/data/Logistically/saves"));
    }

    #[test]
    fn names_are_made_fit_for_a_file() {
        assert_eq!(tidy_name("  First / try: again?. ").as_deref(), Some("First  try again"));
        assert_eq!(tidy_name("../../escape").as_deref(), Some("escape"));
        assert_eq!(tidy_name(" .. "), None);
        assert_eq!(tidy_name("con"), None);
        assert_eq!(tidy_name("LPT1.old"), None);
        assert_eq!(tidy_name("Conway").as_deref(), Some("Conway"));
        assert_eq!(tidy_name(&"x".repeat(200)).map(|n| n.len()), Some(LONGEST_NAME));
    }

    #[test]
    fn a_damaged_file_is_listed_with_the_reason() {
        let scratch = Scratch::new("damaged");
        std::fs::write(path_of(&scratch.0, "Broken"), b"not a game").unwrap();
        std::fs::write(scratch.0.join("notes.txt"), b"nor listed").unwrap();
        let found = list(&scratch.0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Broken");
        assert!(found[0].header.is_err());
        assert!(list(&scratch.0.join("nowhere")).is_empty());
    }

    #[test]
    fn autosaves_take_the_place_of_the_oldest() {
        let scratch = Scratch::new("rotate");
        let mut used = Vec::new();
        for n in 0..5u64 {
            let path = next_autosave(&scratch.0);
            put(&path, b"x").unwrap();
            // Told apart by when they were written, which may be coarser than this loop.
            let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + n);
            File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
            used.push(name_of(&path));
        }
        assert_eq!(used, ["Autosave 1", "Autosave 2", "Autosave 3", "Autosave 1", "Autosave 2"]);
        assert_eq!(list(&scratch.0).len(), AUTOSAVES);
    }

    #[test]
    fn a_file_is_replaced_whole() {
        let scratch = Scratch::new("whole");
        let path = path_of(&scratch.0, "Game");
        put(&path, b"first").unwrap();
        put(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(&scratch.0).unwrap().count(), 1, "nothing half-written is left");
    }

    #[test]
    fn times_and_sizes_read_well() {
        let then = SystemTime::UNIX_EPOCH;
        let after = |seconds| ago(then, then + Duration::from_secs(seconds));
        assert_eq!(after(5), "just now");
        assert_eq!(after(60), "1 minute ago");
        assert_eq!(after(7300), "2 hours ago");
        assert_eq!(after(86_400 * 3), "3 days ago");
        assert_eq!(size_words(1_234), "2 kB");
        assert_eq!(size_words(2_500_000), "2.5 MB");
    }
}
