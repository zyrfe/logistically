//! Saved games: the whole simulation written to a file and read back.
//!
//! [`Simulation`] derives its saved form, so a field added anywhere in the state is saved
//! with it, or does not compile until its type can be. Raise [`SAVE_VERSION`] whenever the
//! state changes shape: the format holds no field names, so an old file cannot be read
//! by a new shape. Not saved, because they come out the same again: the untouched ground
//! and what grows on it, the weather (a climate is saved as the seed and the rules it is
//! made from), the rules and data files, which are the build's own, and searches kept to
//! save time.
use crate::rules::{ProspectKind, Rules};
use crate::Simulation;
use logistically_core::{Catalog, Money};
use logistically_industry::IndustryData;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::io::{Read, Write};
use std::sync::{Mutex, PoisonError};

/// The version of the format this build writes, and the only one it reads.
pub const SAVE_VERSION: u32 = 10;

/// What every saved game begins with.
const MARK: [u8; 8] = *b"LOGISTIC";

/// What a list of saved games shows of each, read without reading the game itself.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SaveHeader {
    pub version: u32,
    /// The map's seed.
    pub seed: u32,
    /// The company's name, or empty if it has none yet.
    pub company: String,
    /// The game's date when it was saved.
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub funds: Money,
    pub track_km: f64,
    pub trains: usize,
}

/// A part of the state as it is saved: see [`Simulation::saved_parts`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SavedPart {
    pub name: &'static str,
    pub bytes: usize,
    pub digest: u64,
}

/// Why a game could not be saved or loaded, in words the player can be shown.
#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    Format(String),
    Version { found: u32, expected: u32 },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Io(e) => write!(f, "The file could not be read or written: {e}."),
            SaveError::Format(what) => write!(f, "This is not a saved game that can be read: {what}."),
            SaveError::Version { found, expected } if found < expected => write!(
                f,
                "This game was saved by an older version of Logistically (format {found}; this one reads format {expected}) and cannot be loaded."
            ),
            SaveError::Version { found, expected } => write!(
                f,
                "This game was saved by a newer version of Logistically (format {found}; this one reads format {expected}) and cannot be loaded."
            ),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SaveError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> Self {
        SaveError::Io(e)
    }
}

/// One of the words the rules give as `&'static str`, read from a file. The program holds
/// each such word once, however many games are loaded.
fn fixed_word(word: String) -> &'static str {
    static WORDS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut words = WORDS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = words.get(word.as_str()) {
        return known;
    }
    let kept: &'static str = Box::leak(word.into_boxed_str());
    words.insert(kept);
    kept
}

/// A [`ProspectKind`] as it is read: the same fields in the same order.
#[derive(Deserialize)]
struct SavedProspectKind {
    works: String,
    recipe: String,
    suffix: String,
    promoters_share: f64,
    model: String,
}

// By hand, because the derived one would only read from text that lasts for ever.
impl<'de> Deserialize<'de> for ProspectKind {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let saved = SavedProspectKind::deserialize(from)?;
        Ok(ProspectKind {
            works: fixed_word(saved.works),
            recipe: fixed_word(saved.recipe),
            suffix: fixed_word(saved.suffix),
            promoters_share: saved.promoters_share,
            model: fixed_word(saved.model),
        })
    }
}

/// The names of everything the state refers to by number. A game can only be read by a
/// build whose data has the same things in the same order.
#[derive(PartialEq, Serialize, Deserialize)]
struct Names {
    goods: Vec<String>,
    works: Vec<(String, usize)>,
    recipes: Vec<String>,
    deposits: Vec<String>,
    stock: Vec<String>,
}

impl Names {
    fn of(rules: &Rules, catalog: &Catalog, industry: &IndustryData) -> Names {
        Names {
            goods: catalog.iter().map(|c| c.key.clone()).collect(),
            works: industry.works.iter().map(|w| (w.key.clone(), w.tiers.len())).collect(),
            recipes: industry.recipes.iter().map(|r| r.key.clone()).collect(),
            deposits: industry.deposits.iter().map(|d| d.key.clone()).collect(),
            stock: rules.stock.iter().map(|k| k.key.clone()).collect(),
        }
    }
}

/// FNV-1a, enough to tell a damaged file from a whole one and one state from another.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3))
}

fn encoded(value: &impl Serialize) -> Result<Vec<u8>, SaveError> {
    postcard::to_stdvec(value).map_err(|e| SaveError::Format(format!("the game could not be written down ({e})")))
}

fn write_part(to: &mut dyn Write, part: &[u8]) -> Result<(), SaveError> {
    to.write_all(&(part.len() as u64).to_le_bytes())?;
    to.write_all(&checksum(part).to_le_bytes())?;
    Ok(to.write_all(part)?)
}

/// Fills `into`, or says that the file stops short.
fn read_exactly(from: &mut dyn Read, into: &mut [u8]) -> Result<(), SaveError> {
    from.read_exact(into).map_err(|e| match e.kind() {
        std::io::ErrorKind::UnexpectedEof => SaveError::Format("the file is cut short".into()),
        _ => SaveError::Io(e),
    })
}

fn read_number(from: &mut dyn Read) -> Result<u64, SaveError> {
    let mut bytes = [0; 8];
    read_exactly(from, &mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn read_part(from: &mut dyn Read) -> Result<Vec<u8>, SaveError> {
    let (length, sum) = (read_number(from)?, read_number(from)?);
    // The length may itself be damaged: take what there is up to it, not room for it.
    let mut part = Vec::new();
    from.take(length).read_to_end(&mut part)?;
    if part.len() as u64 != length {
        return Err(SaveError::Format("the file is cut short".into()));
    }
    if checksum(&part) != sum {
        return Err(SaveError::Format("the file is damaged".into()));
    }
    Ok(part)
}

fn decoded<T: for<'de> Deserialize<'de>>(part: &[u8]) -> Result<T, SaveError> {
    match postcard::take_from_bytes(part) {
        Ok((value, [])) => Ok(value),
        Ok(_) => Err(SaveError::Format("the file holds more than it should".into())),
        Err(e) => Err(SaveError::Format(format!("the file does not make sense ({e})"))),
    }
}

/// Reads only the head of a saved game.
pub fn read_header(from: &mut dyn Read) -> Result<SaveHeader, SaveError> {
    let mut mark = [0; MARK.len()];
    read_exactly(from, &mut mark)?;
    if mark != MARK {
        return Err(SaveError::Format("the file is something else".into()));
    }
    // The version comes before anything whose shape may change with it.
    let mut version = [0; 4];
    read_exactly(from, &mut version)?;
    let found = u32::from_le_bytes(version);
    if found != SAVE_VERSION {
        return Err(SaveError::Version { found, expected: SAVE_VERSION });
    }
    decoded(&read_part(from)?)
}

impl Simulation {
    /// Writes the whole game: a mark and the version, the header, then the state, the last
    /// two each with its length and a checksum.
    pub fn save(&self, to: &mut dyn Write) -> Result<(), SaveError> {
        let state = encoded(&(Names::of(&self.rules, &self.catalog, &self.industry), self))?;
        to.write_all(&MARK)?;
        to.write_all(&SAVE_VERSION.to_le_bytes())?;
        write_part(to, &encoded(&self.save_header())?)?;
        write_part(to, &state)?;
        Ok(to.flush()?)
    }

    /// Reads a whole game back. It needs nothing but the file: the rules and the data files
    /// are not in it, and are those this build ships with.
    pub fn load(from: &mut dyn Read) -> Result<Simulation, SaveError> {
        read_header(from)?;
        let state = read_part(from)?;
        let rules = Rules::default();
        let (catalog, industry, ..) = Self::goods(&rules);
        // The names first: a state that means other things by its numbers is not to be read.
        let (names, state) = postcard::take_from_bytes::<Names>(&state)
            .map_err(|e| SaveError::Format(format!("the file does not make sense ({e})")))?;
        if names != Names::of(&rules, &catalog, &industry) {
            return Err(SaveError::Format("it was played with other goods, works or rolling stock than this version has".into()));
        }
        let mut sim: Simulation = decoded(state)?;
        sim.land.rules.labour = Some(logistically_land::Labour::default());
        sim.line.furnish(catalog.clone(), Self::vehicle_kinds(&rules));
        sim.rules = rules;
        sim.catalog = catalog;
        sim.industry = industry;
        Ok(sim)
    }

    /// What a list of saved games would show of this one if it were saved now.
    pub fn save_header(&self) -> SaveHeader {
        let date = self.calendar().date(self.now());
        SaveHeader {
            version: SAVE_VERSION,
            seed: self.land.terrain.seed(),
            company: String::new(),
            year: date.year,
            month: date.month,
            day: date.day,
            funds: self.economy.cash(crate::PLAYER),
            track_km: self.open_track_km(),
            trains: self.line.railway.trains().count(),
        }
    }

    /// One number for the whole state, the same for two games only if everything saved of
    /// them is the same to the last bit. For bug reports, and for checking that a game runs
    /// the same way twice.
    pub fn digest(&self) -> u64 {
        encoded(self).map_or(0, |state| checksum(&state))
    }

    /// Each part of the state with the bytes it takes in a saved game and its own digest,
    /// to find where two games came apart and what makes a file large.
    pub fn saved_parts(&self) -> Vec<SavedPart> {
        fn part(name: &'static str, value: &impl Serialize) -> SavedPart {
            let state = encoded(value).unwrap_or_default();
            SavedPart { name, bytes: state.len(), digest: checksum(&state) }
        }
        vec![
            part("terrain", &self.land.terrain),
            part("cover", &self.land.cover),
            part("land", &self.land),
            part("line", &self.line),
            part("stocks", &self.stocks),
            part("handling", &self.handling),
            part("economy", &self.economy),
            part("towns", &self.towns),
            part("stations", &self.stations),
            part("ventures", &self.ventures),
            part("services", &self.services),
            part("sections", &self.sections),
            part("bookings", &self.editions),
            part("train graph", &self.tracks),
            part("people", &self.people),
            part("weather", &self.weather),
            part("finance", &self.finance),
            part("reports", &self.books),
            part("country", &(&self.country_record, &self.strikes, &self.dealings)),
            part("woods", &self.woods),
            part("upkeep", &self.upkeep),
            part("water", &self.water),
            part("random numbers", &self.rng),
            part("log", &self.log),
        ]
    }
}
