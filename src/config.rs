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
    pub display: DisplayCfg,
    pub panel: PanelCfg,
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
            display: DisplayCfg::default(),
            panel: PanelCfg::default(),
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FontCfg {
    pub family: String,
    pub size_dip: f32,
    pub weight: String,
}

impl Default for FontCfg {
    fn default() -> Self {
        Self {
            family: "Segoe UI".to_string(),
            size_dip: 13.0,
            weight: "semibold".to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DisplayCfg {
    pub background: bool,
    pub minimal: bool,
    pub orientation: String,
}

impl Default for DisplayCfg {
    fn default() -> Self {
        Self {
            background: true,
            minimal: false,
            orientation: "vertical".to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct PanelCfg {
    pub corner_radius: f32,
    pub border: bool,
    pub border_color: String,
    pub border_width: f32,
    pub gradient: bool,
    pub gradient_color: String,
}

impl Default for PanelCfg {
    fn default() -> Self {
        Self {
            corner_radius: 8.0,
            border: true,
            border_color: "#FFFFFF17".to_string(),
            border_width: 1.0,
            gradient: false,
            gradient_color: "#1A2330".to_string(),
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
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
        let normalized = self.font.weight.trim().to_ascii_lowercase();
        let weight = match normalized.as_str() {
            "light" | "normal" | "semibold" | "bold" => normalized,
            _ => {
                warnings.push(format!(
                    "font.weight invalid '{}', using semibold",
                    self.font.weight
                ));
                "semibold".to_string()
            }
        };
        if weight != self.font.weight {
            self.font.weight = weight;
        }
        let radius = util::clamp_f32(self.panel.corner_radius, 0.0, 24.0);
        if (radius - self.panel.corner_radius).abs() > f32::EPSILON {
            warnings.push(format!(
                "panel.cornerRadius clamped from {} to {radius}",
                self.panel.corner_radius
            ));
            self.panel.corner_radius = radius;
        }
        let border_width = util::clamp_f32(self.panel.border_width, 0.5, 3.0);
        if (border_width - self.panel.border_width).abs() > f32::EPSILON {
            warnings.push(format!(
                "panel.borderWidth clamped from {} to {border_width}",
                self.panel.border_width
            ));
            self.panel.border_width = border_width;
        }
        if util::parse_color(&self.panel.border_color).is_none() {
            warnings.push(format!(
                "panel.borderColor invalid '{}', using default",
                self.panel.border_color
            ));
            self.panel.border_color = PanelCfg::default().border_color;
        }
        if util::parse_color(&self.panel.gradient_color).is_none() {
            warnings.push(format!(
                "panel.gradientColor invalid '{}', using default",
                self.panel.gradient_color
            ));
            self.panel.gradient_color = PanelCfg::default().gradient_color;
        }
        if !allowed_orientation(&self.display.orientation) {
            warnings.push(format!(
                "display.orientation invalid '{}', using vertical",
                self.display.orientation
            ));
            self.display.orientation = "vertical".to_string();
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

fn allowed_orientation(o: &str) -> bool {
    matches!(o, "horizontal" | "vertical")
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
        assert!(c.display.background);
        assert!(!c.display.minimal);
        assert_eq!(c.display.orientation, "vertical");
        assert_eq!(c.font.weight, "semibold");
        assert_eq!(c.panel.corner_radius, 8.0);
    }

    #[test]
    fn invalid_display_panel_and_weight_fall_back() {
        let mut c = Config::default();
        c.display.orientation = "diagonal".into();
        c.font.weight = "hefty".into();
        c.panel.corner_radius = 99.0;
        c.panel.border_width = 0.1;
        c.panel.border_color = "not-a-color".into();
        c.panel.gradient_color = "also-bad".into();
        let warnings = c.validate();
        assert_eq!(c.display.orientation, "vertical");
        assert_eq!(c.font.weight, "semibold");
        assert_eq!(c.panel.corner_radius, 24.0);
        assert_eq!(c.panel.border_width, 0.5);
        assert_eq!(c.panel.border_color, PanelCfg::default().border_color);
        assert_eq!(c.panel.gradient_color, PanelCfg::default().gradient_color);
        assert!(warnings.iter().any(|w| w.contains("display.orientation")));
        assert!(warnings.iter().any(|w| w.contains("font.weight")));
        assert!(warnings.iter().any(|w| w.contains("panel.cornerRadius")));
        assert!(warnings.iter().any(|w| w.contains("panel.borderColor")));
    }

    #[test]
    fn old_settings_without_new_keys_use_defaults() {
        let path = temp_file("old");
        std::fs::write(
            &path,
            r#"{"schemaVersion":1,"pollMs":250,"font":{"family":"Segoe UI","sizeDip":13.0}}"#,
        )
        .unwrap();
        let out = load_from(&path);
        assert_eq!(out.config.poll_ms, 250);
        assert!(out.config.display.background);
        assert!(!out.config.display.minimal);
        assert_eq!(out.config.display.orientation, "vertical");
        assert_eq!(out.config.font.weight, "semibold");
        assert_eq!(out.config.panel.corner_radius, 8.0);
        assert!(out.warnings.is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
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
        c.display.minimal = true;
        c.display.orientation = "horizontal".into();
        c.font.weight = "bold".into();
        c.panel.gradient = true;
        save_to(&path, &c).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text.replacen('{', "{\n  \"futureKey\": 42,", 1);
        std::fs::write(&path, text).unwrap();
        let out = load_from(&path);
        assert_eq!(out.config.poll_ms, 250);
        assert!(out.config.rows.igpu);
        assert!(out.config.display.minimal);
        assert_eq!(out.config.display.orientation, "horizontal");
        assert_eq!(out.config.font.weight, "bold");
        assert!(out.config.panel.gradient);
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
