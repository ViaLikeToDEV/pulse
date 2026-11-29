use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::util;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub schema_version: u32,
    pub poll_ms: u32,
    pub opacity: f32,
    pub click_through: bool,
    pub position: Position,
    pub scale: f32,
    pub font: FontCfg,
    pub rows: Rows,
    pub colors: Colors,
    pub thresholds: Thresholds,
    pub hotkeys: Hotkeys,
    pub start_with_windows: bool,
    pub cpu_temp_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            poll_ms: 1000,
            opacity: 0.85,
            click_through: true,
            position: Position::default(),
            scale: 1.0,
            font: FontCfg::default(),
            rows: Rows::default(),
            colors: Colors::default(),
            thresholds: Thresholds::default(),
            hotkeys: Hotkeys::default(),
            start_with_windows: true,
            cpu_temp_enabled: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Position {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub monitor: Option<String>,
    pub margin: i32,
    pub anchor: String,
}

impl Default for Position {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            monitor: None,
            margin: 16,
            anchor: "top-right".to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct FontCfg {
    pub family: String,
    pub size_dip: f32,
}

impl Default for FontCfg {
    fn default() -> Self {
        Self {
            family: "Segoe UI".to_string(),
            size_dip: 13.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Rows {
    pub cpu: bool,
    pub gpu: bool,
    pub igpu: bool,
    pub ram: bool,
    pub cpu_temp: bool,
    pub gpu_temp: bool,
    pub sys_temp: bool,
    pub vram: bool,
}

impl Default for Rows {
    fn default() -> Self {
        Self {
            cpu: true,
            gpu: true,
            igpu: false,
            ram: true,
            cpu_temp: true,
            gpu_temp: true,
            sys_temp: false,
            vram: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Colors {
    pub bg: String,
    pub text: String,
    pub label: String,
    pub ok: String,
    pub warn: String,
    pub crit: String,
    pub track: String,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            bg: "#0B0F14".to_string(),
            text: "#FFFFFF".to_string(),
            label: "#9AA4B2".to_string(),
            ok: "#4ADE80".to_string(),
            warn: "#FBBF24".to_string(),
            crit: "#F87171".to_string(),
            track: "#FFFFFF14".to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Thresholds {
    pub util_warn: f32,
    pub util_crit: f32,
    pub temp_warn: f32,
    pub temp_crit: f32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            util_warn: 70.0,
            util_crit: 90.0,
            temp_warn: 77.0,
            temp_crit: 90.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Hotkeys {
    pub toggle_click_through: String,
    pub toggle_overlay: String,
    pub reload: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            toggle_click_through: "Ctrl+Alt+L".to_string(),
            toggle_overlay: "Ctrl+Alt+H".to_string(),
            reload: "Ctrl+Alt+R".to_string(),
        }
    }
}

pub struct LoadOutcome {
    pub config: Config,
    pub warnings: Vec<String>,
}

impl Config {
    pub fn validate(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        let poll = util::clamp_u32(self.poll_ms, 100, 10_000);
        if poll != self.poll_ms {
            warnings.push(format!("pollMs clamped from {} to {poll}", self.poll_ms));
            self.poll_ms = poll;
        }
        let opacity = util::clamp_f32(self.opacity, 0.2, 1.0);
        if (opacity - self.opacity).abs() > f32::EPSILON {
            warnings.push(format!("opacity clamped from {} to {opacity}", self.opacity));
            self.opacity = opacity;
        }
        let scale = util::clamp_f32(self.scale, 0.6, 2.5);
        if (scale - self.scale).abs() > f32::EPSILON {
            warnings.push(format!("scale clamped from {} to {scale}", self.scale));
            self.scale = scale;
        }
        let size = util::clamp_f32(self.font.size_dip, 8.0, 32.0);
        if (size - self.font.size_dip).abs() > f32::EPSILON {
            warnings.push(format!("font.sizeDip clamped from {} to {size}", self.font.size_dip));
            self.font.size_dip = size;
        }
        let margin = self.position.margin.clamp(0, 400);
        if margin != self.position.margin {
            warnings.push(format!("position.margin clamped from {} to {margin}", self.position.margin));
            self.position.margin = margin;
        }
        if self.font.family.trim().is_empty() {
            self.font.family = "Segoe UI".to_string();
            warnings.push("font.family empty, using Segoe UI".to_string());
        }
        let t = &mut self.thresholds;
        t.util_warn = util::clamp_f32(t.util_warn, 1.0, 99.0);
        t.util_crit = util::clamp_f32(t.util_crit, t.util_warn + 1.0, 100.0);
        t.temp_warn = util::clamp_f32(t.temp_warn, 1.0, 124.0);
        t.temp_crit = util::clamp_f32(t.temp_crit, t.temp_warn + 1.0, 125.0);
        allowed_anchor(&self.position.anchor)
            .unwrap_or_else(|| {
                warnings.push("position.anchor invalid, using top-right".to_string());
                self.position.anchor = "top-right".to_string();
            });
        let mut invalid_color: Option<(&str, String)> = None;
        for (name, value) in [
            ("colors.bg", &self.colors.bg),
            ("colors.text", &self.colors.text),
            ("colors.label", &self.colors.label),
            ("colors.ok", &self.colors.ok),
            ("colors.warn", &self.colors.warn),
            ("colors.crit", &self.colors.crit),
            ("colors.track", &self.colors.track),
        ] {
            if util::parse_color(value).is_none() {
                invalid_color = Some((name, value.clone()));
                break;
            }
        }
        if let Some((name, value)) = invalid_color {
            warnings.push(format!("{name} invalid color '{value}', using defaults"));
            self.colors = Colors::default();
        }
        warnings
    }
}

fn allowed_anchor(a: &str) -> Option<()> {
    match a {
        "top-left" | "top-right" | "bottom-left" | "bottom-right" | "center-top" | "custom" => {
            Some(())
        }
        _ => None,
    }
}

pub fn load() -> LoadOutcome {
    let path = util::config_path();
    load_from(&path)
}

pub fn load_from(path: &Path) -> LoadOutcome {
    util::ensure_dirs();
    let mut warnings = Vec::new();
    let mut config = if !path.exists() {
        let cfg = Config::default();
        let _ = save_to(path, &cfg);
        cfg
    } else {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Config>(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    let backup = path.with_file_name("settings.bad.json");
                    let _ = std::fs::copy(path, &backup);
                    warnings.push(format!(
                        "settings.json is invalid ({e}); backed up to {} and using defaults",
                        backup.display()
                    ));
                    Config::default()
                }
            },
            Err(e) => {
                warnings.push(format!("cannot read settings.json ({e}); using defaults"));
                Config::default()
            }
        }
    };
    warnings.extend(config.validate());
    let _ = save_to(path, &config);
    LoadOutcome { config, warnings }
}

pub fn save_to(path: &Path, config: &Config) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(config)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, path)
}

pub fn save(config: &Config) -> std::io::Result<()> {
    save_to(&util::config_path(), config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pulse-test-{}-{}", std::process::id(), name));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn defaults_are_valid() {
        let mut c = Config::default();
        assert!(c.validate().is_empty());
    }

    #[test]
    fn clamps_bad_values() {
        let mut c = Config::default();
        c.poll_ms = 5;
        c.opacity = 9.0;
        c.scale = 0.1;
        c.thresholds.util_warn = 95.0;
        c.thresholds.util_crit = 10.0;
        c.position.anchor = "nope".into();
        c.colors.text = "not-a-color".into();
        let warnings = c.validate();
        assert_eq!(c.poll_ms, 100);
        assert_eq!(c.opacity, 1.0);
        assert_eq!(c.scale, 0.6);
        assert!(c.thresholds.util_crit > c.thresholds.util_warn);
        assert_eq!(c.position.anchor, "top-right");
        assert!(warnings.len() >= 4);
    }

    #[test]
    fn roundtrip_and_unknown_keys() {
        let path = temp_file("roundtrip");
        let mut c = Config::default();
        c.poll_ms = 250;
        c.rows.igpu = true;
        save_to(&path, &c).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.replacen('{', "{\n  \"futureKey\": 42,", 1);
        std::fs::write(&path, text).unwrap();
        let out = load_from(&path);
        assert_eq!(out.config.poll_ms, 250);
        assert!(out.config.rows.igpu);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn malformed_json_falls_back() {
        let path = temp_file("malformed");
        std::fs::write(&path, "{ this is not json").unwrap();
        let out = load_from(&path);
        assert_eq!(out.config.poll_ms, 1000);
        assert!(out.warnings.iter().any(|w| w.contains("invalid")));
        assert!(path.with_file_name("settings.bad.json").exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_file_creates_defaults() {
        let path = temp_file("missing");
        let out = load_from(&path);
        assert_eq!(out.config.poll_ms, 1000);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
