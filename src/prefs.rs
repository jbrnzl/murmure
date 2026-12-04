use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::flavor;
use crate::theme::{SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub sidebar_width: f32,
    pub sidebar_hidden: bool,
    pub notifications_hint_hidden: bool,
    pub appearance: Appearance,
    pub notification_text: bool,
    pub typing_notices: bool,
    pub read_receipts: bool,
    pub stack_muted: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            sidebar_width: SIDEBAR_DEFAULT_WIDTH,
            sidebar_hidden: false,
            notifications_hint_hidden: false,
            appearance: Appearance::System,
            notification_text: true,
            typing_notices: true,
            read_receipts: true,
            stack_muted: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(flavor::DATA_DIR).join("prefs.json"))
}

impl Prefs {
    pub fn load() -> Self {
        let mut prefs: Self = path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        prefs.sidebar_width = prefs
            .sidebar_width
            .clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
        prefs
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(path, bytes);
        }
    }
}
