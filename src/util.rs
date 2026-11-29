use std::path::PathBuf;

pub const APP_NAME: &str = "PulseOverlay";

pub fn local_app_data() -> PathBuf {
    if let Some(v) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(v);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn app_dir() -> PathBuf {
    local_app_data().join(APP_NAME)
}

pub fn config_path() -> PathBuf {
    app_dir().join("settings.json")
}

pub fn log_path() -> PathBuf {
    app_dir().join("logs").join("pulse.log")
}

pub fn setup_result_path() -> PathBuf {
    app_dir().join("setup-result.json")
}

pub fn ensure_dirs() {
    let _ = std::fs::create_dir_all(app_dir());
    let _ = std::fs::create_dir_all(app_dir().join("logs"));
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if !v.is_finite() {
        lo
    } else {
        v.max(lo).min(hi)
    }
}

pub fn clamp_u32(v: u32, lo: u32, hi: u32) -> u32 {
    v.max(lo).min(hi)
}

/// Parses `#RRGGBB` or `#AARRGGBB` (alpha first, Win32-style) into RGBA 0.0..=1.0.
pub fn parse_color(hex: &str) -> Option<[f32; 4]> {
    let s = hex.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    match s.len() {
        6 => {
            let (r, g, b) = (byte(0)?, byte(2)?, byte(4)?);
            Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
        }
        8 => {
            let (a, r, g, b) = (byte(0)?, byte(2)?, byte(4)?, byte(6)?);
            Some([
                r as f32 / 255.0,
                g as f32 / 255.0,
                b as f32 / 255.0,
                a as f32 / 255.0,
            ])
        }
        _ => None,
    }
}

pub fn parse_color_or(hex: &str, fallback: [f32; 4]) -> [f32; 4] {
    parse_color(hex).unwrap_or(fallback)
}

pub fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn timestamp_string() -> String {
    let ms = now_unix_ms();
    let secs = ms / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Days since epoch -> civil date (simple algorithm).
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        y,
        mo,
        d,
        h,
        m,
        s,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_parsing() {
        assert_eq!(parse_color("#FF0000"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(parse_color("00FF00"), Some([0.0, 1.0, 0.0, 1.0]));
        let a = parse_color("#80FFFFFF").unwrap();
        assert!((a[3] - 128.0 / 255.0).abs() < 0.001);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("zzzzzz"), None);
        assert_eq!(parse_color(""), None);
    }

    #[test]
    fn clamps() {
        assert_eq!(clamp_f32(f32::NAN, 0.2, 1.0), 0.2);
        assert_eq!(clamp_f32(5.0, 0.2, 1.0), 1.0);
        assert_eq!(clamp_u32(0, 100, 10_000), 100);
    }

    #[test]
    fn timestamp_shape() {
        let s = timestamp_string();
        assert_eq!(s.len(), 23, "{s}");
        assert_eq!(&s[4..5], "-");
        assert_eq!(&s[10..11], " ");
    }
}
