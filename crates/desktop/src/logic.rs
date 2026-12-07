use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub model_path: String,
    pub microphone: String,
    pub style: String,
    pub hinglish: bool,
    pub hold: bool,
    pub gpu: bool,
    pub cloud: bool,
    pub formatter_exe: String,
    pub formatter_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_path: String::new(),
            microphone: String::new(),
            style: "Auto".into(),
            hinglish: true,
            hold: false,
            gpu: false,
            cloud: false,
            formatter_exe: String::new(),
            formatter_model: String::new(),
        }
    }
}

pub fn load(path: &Path) -> Settings {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|err| err.to_string())?; }
    let bytes = serde_json::to_vec_pretty(settings).map_err(|err| err.to_string())?;
    fs::write(path, bytes).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_without_a_transcript() {
        let path = std::env::temp_dir().join("flowtype-settings-test.json");
        let mut settings = Settings::default();
        settings.model_path = "model.bin".into();
        settings.cloud = false;
        save(&path, &settings).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded, settings);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("transcript"));
        let _ = fs::remove_file(path);
    }
}
