use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub light: bool,
    pub mono_art: bool,
    pub animate: bool,
    pub volume: f32,
    pub high_quality: bool,
    pub autoplay: bool,
    pub country: String,
    pub suspend: bool,
    /// Id of the user's own Discord application; empty turns the status off.
    pub discord_id: String,
    /// Last queue: song ids, position, seconds.
    pub session: Option<(Vec<String>, usize, f64)>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            light: false,
            mono_art: true,
            animate: true,
            volume: 0.6,
            high_quality: true,
            autoplay: false,
            country: "pl".into(),
            suspend: true,
            discord_id: String::new(),
            session: None,
        }
    }
}

pub fn data_dir() -> PathBuf {
    let d = std::env::var_os("RIFFLE_DATA").map(PathBuf::from).unwrap_or_else(|| dirs::data_local_dir().unwrap_or_default().join("Riffle"));
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Playback errors, for diagnosing. Starts over when it grows past 256 KB.
pub fn log(line: &str) {
    use std::io::Write;
    let path = data_dir().join("errors.log");
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(path) {
        let secs = std::time::UNIX_EPOCH.elapsed().map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{secs} {line}");
    }
}

impl Config {
    pub fn load() -> Self {
        std::fs::read(data_dir().join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = data_dir().join("config.json");
        let tmp = path.with_extension("tmp");
        if let Ok(b) = serde_json::to_vec_pretty(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(tmp, path);
        }
    }
}
