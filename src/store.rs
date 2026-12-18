//! The game in progress, statistics and preferences, kept in one JSON file.

use crate::game::Game;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub played: u32,
    pub won: u32,
    pub streak: u32,
    pub best_seconds: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub number: u32,
    pub game: Game,
    pub history: Vec<Game>,
    pub seconds: f64,
    /// Whether this deal has been added to the statistics yet.
    pub counted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Save {
    pub session: Option<Session>,
    pub stats: Stats,
    pub theme: usize,
}

impl Default for Save {
    fn default() -> Self {
        // Midnight, so the game is easy to tell apart from its sibling Solitaire.
        Save { session: None, stats: Stats::default(), theme: 1 }
    }
}

impl Save {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut save: Save = match serde_json::from_str(&text) {
            Ok(save) => save,
            Err(error) => {
                // Keep the unreadable file rather than overwriting someone's statistics.
                eprintln!("freecell: could not read {}: {error}", path.display());
                let _ = std::fs::rename(path, path.with_extension("json.broken"));
                return Self::default();
            }
        };
        if let Some(s) = &save.session
            && !(s.game.is_valid() && s.history.iter().all(Game::is_valid))
        {
            save.session = None;
        }
        save
    }

    /// Writes to a temporary file first so a crash cannot leave half a save.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_vec(self)?)?;
        std::fs::rename(temporary, path)
    }
}

pub fn default_path() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    Some(data.join("freecell/save.json"))
}
