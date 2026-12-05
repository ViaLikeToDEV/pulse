//! Built-in style presets.
//!
//! A preset is a bundle of colours, typography and panel styling. Selecting one
//! writes those values into the configuration; the individual values stay
//! authoritative, so the active preset is derived by comparing them.

use crate::config::{Colors, Config, PanelCfg};
use crate::util;

pub struct Theme {
    pub id: &'static str,
    pub label: &'static str,
    pub bg: &'static str,
    pub text: &'static str,
    pub label_color: &'static str,
    pub ok: &'static str,
    pub warn: &'static str,
    pub crit: &'static str,
    pub track: &'static str,
    pub font_family: &'static str,
    pub font_weight: &'static str,
    pub corner_radius: f32,
    pub border: bool,
    pub border_color: &'static str,
    pub border_width: f32,
    pub gradient: bool,
    pub gradient_color: &'static str,
}

impl Theme {
    pub fn colors(&self) -> Colors {
        Colors {
            bg: self.bg.to_string(),
            text: self.text.to_string(),
            label: self.label_color.to_string(),
            ok: self.ok.to_string(),
            warn: self.warn.to_string(),
            crit: self.crit.to_string(),
            track: self.track.to_string(),
        }
    }

    pub fn panel(&self) -> PanelCfg {
        PanelCfg {
            corner_radius: self.corner_radius,
            border: self.border,
            border_color: self.border_color.to_string(),
            border_width: self.border_width,
            gradient: self.gradient,
            gradient_color: self.gradient_color.to_string(),
        }
    }

    pub fn matches(&self, cfg: &Config) -> bool {
        let c = &cfg.colors;
        let p = &cfg.panel;
        color_eq(&c.bg, self.bg)
            && color_eq(&c.text, self.text)
            && color_eq(&c.label, self.label_color)
            && color_eq(&c.ok, self.ok)
            && color_eq(&c.warn, self.warn)
            && color_eq(&c.crit, self.crit)
            && color_eq(&c.track, self.track)
            && cfg.font.family.eq_ignore_ascii_case(self.font_family)
            && cfg.font.weight.eq_ignore_ascii_case(self.font_weight)
            && (p.corner_radius - self.corner_radius).abs() < f32::EPSILON
            && p.border == self.border
            && color_eq(&p.border_color, self.border_color)
            && (p.border_width - self.border_width).abs() < f32::EPSILON
            && p.gradient == self.gradient
            && color_eq(&p.gradient_color, self.gradient_color)
    }
}

fn color_eq(a: &str, b: &str) -> bool {
    match (util::parse_color(a), util::parse_color(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b),
    }
}

pub fn apply(cfg: &mut Config, theme: &Theme) {
    cfg.colors = theme.colors();
    cfg.font.family = theme.font_family.to_string();
    cfg.font.weight = theme.font_weight.to_string();
    cfg.panel = theme.panel();
}

pub fn active(cfg: &Config) -> Option<&'static Theme> {
    THEMES.iter().find(|theme| theme.matches(cfg))
}

/// The order here is the tray menu order.
pub static THEMES: [Theme; 10] = [
    Theme {
        id: "classic",
        label: "Classic",
        bg: "#0B0F14",
        text: "#FFFFFF",
        label_color: "#9AA4B2",
        ok: "#4ADE80",
        warn: "#FBBF24",
        crit: "#F87171",
        track: "#FFFFFF14",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 8.0,
        border: true,
        border_color: "#FFFFFF17",
        border_width: 1.0,
        gradient: false,
        gradient_color: "#1A2330",
    },
    Theme {
        id: "midnight",
        label: "Midnight",
        bg: "#07101F",
        text: "#E6F0FF",
        label_color: "#7E93B3",
        ok: "#38BDF8",
        warn: "#FBBF24",
        crit: "#FB7185",
        track: "#FFFFFF12",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 10.0,
        border: true,
        border_color: "#38BDF826",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#0D1B33",
    },
    Theme {
        id: "neon",
        label: "Neon",
        bg: "#05060A",
        text: "#F5F3FF",
        label_color: "#A78BFA",
        ok: "#22D3EE",
        warn: "#FDE047",
        crit: "#FF5D8F",
        track: "#FFFFFF10",
        font_family: "Segoe UI",
        font_weight: "bold",
        corner_radius: 4.0,
        border: true,
        border_color: "#22D3EE40",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#120A1F",
    },
    Theme {
        id: "terminal",
        label: "Terminal",
        bg: "#000000",
        text: "#B6F7C1",
        label_color: "#4ADE80",
        ok: "#22C55E",
        warn: "#EAB308",
        crit: "#EF4444",
        track: "#22C55E20",
        font_family: "Consolas",
        font_weight: "normal",
        corner_radius: 0.0,
        border: true,
        border_color: "#22C55E33",
        border_width: 1.0,
        gradient: false,
        gradient_color: "#03110A",
    },
    Theme {
        id: "carbon",
        label: "Carbon",
        bg: "#101214",
        text: "#F2F4F7",
        label_color: "#8B949E",
        ok: "#F97316",
        warn: "#FACC15",
        crit: "#EF4444",
        track: "#FFFFFF12",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 6.0,
        border: true,
        border_color: "#F9731633",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#1A1D21",
    },
    Theme {
        id: "ocean",
        label: "Ocean",
        bg: "#041C24",
        text: "#E0FBFF",
        label_color: "#67C7D8",
        ok: "#2DD4BF",
        warn: "#FBBF24",
        crit: "#FB7185",
        track: "#FFFFFF10",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 12.0,
        border: true,
        border_color: "#2DD4BF33",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#06323F",
    },
    Theme {
        id: "sakura",
        label: "Sakura",
        bg: "#1A0B14",
        text: "#FFE4F1",
        label_color: "#C99BB4",
        ok: "#F472B6",
        warn: "#FCD34D",
        crit: "#FB7185",
        track: "#FFFFFF12",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 14.0,
        border: true,
        border_color: "#F472B633",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#2A1020",
    },
    Theme {
        id: "amber",
        label: "Amber",
        bg: "#0C0903",
        text: "#FFE9B8",
        label_color: "#B99A5B",
        ok: "#F59E0B",
        warn: "#FBBF24",
        crit: "#EF4444",
        track: "#FFFFFF10",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 2.0,
        border: true,
        border_color: "#F59E0B33",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#1A1206",
    },
    Theme {
        id: "mono",
        label: "Mono",
        bg: "#0A0A0A",
        text: "#FAFAFA",
        label_color: "#A3A3A3",
        ok: "#FAFAFA",
        warn: "#E5E5E5",
        crit: "#FFFFFF",
        track: "#FFFFFF14",
        font_family: "Segoe UI",
        font_weight: "normal",
        corner_radius: 0.0,
        border: true,
        border_color: "#FFFFFF1F",
        border_width: 1.0,
        gradient: false,
        gradient_color: "#161616",
    },
    Theme {
        id: "paper",
        label: "Paper",
        bg: "#F5F1E8",
        text: "#1F2937",
        label_color: "#6B7280",
        ok: "#15803D",
        warn: "#B45309",
        crit: "#B91C1C",
        track: "#00000014",
        font_family: "Segoe UI",
        font_weight: "semibold",
        corner_radius: 10.0,
        border: true,
        border_color: "#0000001F",
        border_width: 1.0,
        gradient: true,
        gradient_color: "#E8E0D0",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn default_config_is_classic() {
        assert_eq!(active(&Config::default()).map(|t| t.id), Some("classic"));
    }

    #[test]
    fn every_theme_applies_cleanly_and_matches() {
        for theme in THEMES.iter() {
            let mut cfg = Config::default();
            apply(&mut cfg, theme);
            assert!(cfg.validate().is_empty(), "{} produced warnings", theme.id);
            assert_eq!(
                active(&cfg).map(|t| t.id),
                Some(theme.id),
                "{} did not round-trip",
                theme.id
            );
        }
    }

    #[test]
    fn apply_preserves_non_style_settings() {
        let mut cfg = Config::default();
        cfg.display.minimal = true;
        cfg.display.orientation = "horizontal".into();
        cfg.rows.cpu = false;
        cfg.opacity = 0.4;
        cfg.font.size_dip = 17.0;
        apply(&mut cfg, &THEMES[3]);
        assert!(cfg.display.minimal);
        assert_eq!(cfg.display.orientation, "horizontal");
        assert!(!cfg.rows.cpu);
        assert_eq!(cfg.opacity, 0.4);
        assert_eq!(cfg.font.size_dip, 17.0);
    }

    #[test]
    fn edited_style_becomes_custom() {
        let mut cfg = Config::default();
        cfg.colors.ok = "#123456".into();
        assert!(active(&cfg).is_none());
    }

    #[test]
    fn color_case_and_format_still_match() {
        let mut cfg = Config::default();
        cfg.colors.ok = "#4ade80".into();
        cfg.panel.border_color = "FFFFFF17".into();
        assert_eq!(active(&cfg).map(|t| t.id), Some("classic"));
    }
}
