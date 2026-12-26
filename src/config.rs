use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DubMode {
    Translate,
    Original,
}

impl Default for DubMode {
    fn default() -> Self {
        Self::Translate
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueMode {
    /// Prioridad al presente: si sale una frase nueva, corta la anterior para no ir atrasado.
    Interrupt,
    /// Secuencial: termina la frase actual (cola máxima de 2 para no acumular lag).
    Sequential,
}

impl Default for QueueMode {
    fn default() -> Self {
        Self::Sequential
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlossaryRule {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterVoiceRule {
    pub name: String,
    pub voice_id: String,
    pub rate_offset: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameProfile {
    pub name: String,
    /// [x1, y1, x2, y2] en coordenadas de pantalla virtuales
    pub subtitle_region: [i32; 4],
    pub source_lang: String,
    pub target_lang: String,
    pub mode: DubMode,
    pub scan_interval_ms: u64,
    pub cooldown_secs: f32,
}

impl Default for GameProfile {
    fn default() -> Self {
        Self {
            name: "General".to_string(),
            subtitle_region: [280, 820, 1640, 1020],
            source_lang: "auto".to_string(),
            target_lang: "es".to_string(),
            mode: DubMode::Translate,
            scan_interval_ms: 140,
            cooldown_secs: 8.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub active_profile_index: usize,
    pub profiles: Vec<GameProfile>,
    pub queue_mode: QueueMode,
    pub volume: u8,         // 0..=100
    pub speaking_rate: i32, // SAPI5: -6..=8
    pub voice_translate: String,
    pub voice_original: String,
    pub always_on_top: bool,
    pub beep_feedback: bool,
    pub show_overlay: bool,
    pub overlay_locked: bool,
    pub overlay_font_size: f32,
    pub overlay_opacity: u8,
    pub strip_speaker_prefix: bool,
    pub character_voices: Vec<CharacterVoiceRule>,
    pub min_chars: usize,
    pub ignore_keywords: Vec<String>,
    pub glossary: Vec<GlossaryRule>,
    pub diff_threshold: f32,
    pub similarity_threshold: f32,
    pub hotkey_toggle: String,
    pub hotkey_stop: String,
    pub hotkey_calibrate: String,
    pub hotkey_test: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_profile_index: 0,
            profiles: vec![
                GameProfile {
                    name: "Personalizado".to_string(),
                    subtitle_region: [658, 899, 1437, 1079],
                    source_lang: "auto".to_string(),
                    target_lang: "es".to_string(),
                    mode: DubMode::Translate,
                    scan_interval_ms: 120,
                    cooldown_secs: 8.0,
                },
                GameProfile {
                    name: "General".to_string(),
                    subtitle_region: [280, 820, 1640, 1020],
                    source_lang: "auto".to_string(),
                    target_lang: "es".to_string(),
                    mode: DubMode::Translate,
                    scan_interval_ms: 140,
                    cooldown_secs: 8.0,
                },
            ],
            queue_mode: QueueMode::Sequential,
            volume: 92,
            speaking_rate: 3,
            voice_translate: String::new(),
            voice_original: String::new(),
            always_on_top: true,
            beep_feedback: true,
            show_overlay: false,
            overlay_locked: true,
            overlay_font_size: 20.0,
            overlay_opacity: 82,
            strip_speaker_prefix: true,
            character_voices: vec![],
            min_chars: 4,
            ignore_keywords: vec![
                "FPS".to_string(),
                "PING".to_string(),
                "LOADING".to_string(),
            ],
            glossary: vec![
                GlossaryRule {
                    from: "homie".to_string(),
                    to: "colega".to_string(),
                },
                GlossaryRule {
                    from: "bro".to_string(),
                    to: "tío".to_string(),
                },
            ],
            diff_threshold: 2.2,
            similarity_threshold: 0.78,
            hotkey_toggle: "ctrl+alt+g".to_string(),
            hotkey_stop: "ctrl+alt+x".to_string(),
            hotkey_calibrate: "ctrl+alt+c".to_string(),
            hotkey_test: "ctrl+alt+v".to_string(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("config.json")))
            .unwrap_or_else(|| PathBuf::from("config.json"))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
                if cfg.profiles.is_empty() {
                    cfg.profiles.push(GameProfile::default());
                }
                if cfg.active_profile_index >= cfg.profiles.len() {
                    cfg.active_profile_index = 0;
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn active_profile(&self) -> &GameProfile {
        let idx = self
            .active_profile_index
            .min(self.profiles.len().saturating_sub(1));
        &self.profiles[idx]
    }

    pub fn active_profile_mut(&mut self) -> &mut GameProfile {
        if self.profiles.is_empty() {
            self.profiles.push(GameProfile::default());
        }
        let idx = self
            .active_profile_index
            .min(self.profiles.len().saturating_sub(1));
        &mut self.profiles[idx]
    }
}
