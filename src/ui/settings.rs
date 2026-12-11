//! What the person chose for this computer only, kept in the configuration folder.

use std::path::PathBuf;

use gtk::glib;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Fetch a preview of the first link of a message being written. Off until the person turns
    /// it on, since fetching tells the site this computer's address.
    #[serde(default)]
    pub link_previews: bool,
}

fn path() -> PathBuf {
    glib::user_config_dir().join("buccanet").join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read(path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path();
    std::fs::create_dir_all(path.parent().expect("a folder")).map_err(|error| error.to_string())?;
    std::fs::write(path, serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?).map_err(|error| error.to_string())
}
