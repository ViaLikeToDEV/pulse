//! Direct2D + DirectWrite rendering into a 32bpp DIB, published through
//! UpdateLayeredWindow for true per-pixel alpha.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, UpdateLayeredWindow, ULW_ALPHA};

use crate::config::{Config, Thresholds};
use crate::metrics::Snapshot;
use crate::util;

const WIDTH_DIP: f32 = 258.0;
const PADDING_DIP: f32 = 10.0;
const ROW_H_DIP: f32 = 24.0;
const BAR_LEFT: f32 = 60.0;
const BAR_WIDTH: f32 = 86.0;
const BAR_HEIGHT: f32 = 6.0;
const DETAIL_LEFT: f32 = 150.0;
const DETAIL_RIGHT: f32 = 202.0;
const VALUE_LEFT: f32 = 204.0;
const VALUE_RIGHT: f32 = 248.0;
const LABEL_RIGHT: f32 = 54.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorKind {
    Text,
    Label,
    Ok,
    Warn,
    Crit,
}

#[derive(Clone, Debug)]
pub struct RowSpec {
    pub label: String,
    pub value: String,
    pub detail: String,
    pub fraction: Option<f32>,
    pub value_color: ColorKind,
    pub bar_color: ColorKind,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub rows: Vec<RowSpec>,
}

impl Layout {
    pub fn height_dip(&self) -> f32 {
        PADDING_DIP * 2.0 + self.rows.len() as f32 * ROW_H_DIP
    }

    pub fn pixel_size(&self, cfg: &Config, dpi_scale: f32) -> (i32, i32) {
        let s = dpi_scale * cfg.scale;
        let w = (WIDTH_DIP * s).round().max(40.0) as i32;
        let h = (self.height_dip() * s).round().max(20.0) as i32;
        (w, h)
    }

    /// Stable key of what is displayed; used to skip redundant repaints.
    pub fn repaint_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for r in &self.rows {
            r.label.hash(&mut h);
            r.value.hash(&mut h);
            r.detail.hash(&mut h);
            r.fraction.map(|f| (f * 1000.0) as i64).hash(&mut h);
            (r.value_color as u8).hash(&mut h);
            (r.bar_color as u8).hash(&mut h);
        }
        h.finish()
    }
}

fn pct_text(pct: Option<f32>) -> String {
    match pct {
        Some(v) => format!("{}%", v.round().clamp(0.0, 100.0) as i32),
        None => "—".to_string(),
    }
}

fn temp_text(t: Option<f32>) -> String {
    match t {
        Some(v) => format!("{}°C", v.round() as i32),
        None => "—".to_string(),
    }
}

fn util_color(pct: Option<f32>, t: &Thresholds) -> ColorKind {
    match pct {
        Some(v) if v >= t.util_crit => ColorKind::Crit,
        Some(v) if v >= t.util_warn => ColorKind::Warn,
        Some(_) => ColorKind::Ok,
        None => ColorKind::Label,
    }
}

fn temp_color(t: Option<f32>, th: &Thresholds) -> ColorKind {
    match t {
        Some(v) if v >= th.temp_crit => ColorKind::Crit,
        Some(v) if v >= th.temp_warn => ColorKind::Warn,
        Some(_) => ColorKind::Text,
        None => ColorKind::Label,
    }
}

pub fn build_layout(snap: &Snapshot, cfg: &Config) -> Layout {
    let mut rows = Vec::new();
    if cfg.rows.cpu {
        let cpu_temp = if cfg.rows.cpu_temp {
            Some(snap.cpu_temp_c)
        } else {
            None
        };
        rows.push(RowSpec {
            label: "CPU".to_string(),
            value: pct_text(snap.cpu_pct),
            detail: match cpu_temp {
                Some(t) => temp_text(t),
                None => String::new(),
            },
            fraction: snap.cpu_pct.map(|v| v / 100.0),
            value_color: util_color(snap.cpu_pct, &cfg.thresholds),
            bar_color: util_color(snap.cpu_pct, &cfg.thresholds),
        });
        if let Some(t) = cpu_temp {
            // The temperature shares the CPU row; color the row's detail via a
            // dedicated marker is not needed for v1, but keep the value colored
            // by the highest severity of load/temperature.
            if let Some(last) = rows.last_mut() {
                let tc = temp_color(t, &cfg.thresholds);
                if (tc == ColorKind::Crit && last.bar_color != ColorKind::Crit)
                    || (tc == ColorKind::Warn && last.bar_color == ColorKind::Ok)
                {
                    last.bar_color = tc;
                }
            }
        }
    }
    if cfg.rows.gpu {
        let mut detail = String::new();
        if cfg.rows.gpu_temp || cfg.rows.vram {
            let temp = if cfg.rows.gpu_temp {
                Some(snap.gpu_temp_c.map(|t| t as f32))
            } else {
                None
            };
            let vram = if cfg.rows.vram {
                match (snap.vram_used_mb, snap.vram_total_mb) {
                    (Some(used), Some(_)) => Some(used as f32 / 1024.0),
                    _ => None,
                }
            } else {
                None
            };
            detail = match (temp, vram) {
                (Some(t), Some(g)) => format!("{} {:.1}G", temp_text(t), g),
                (Some(t), None) => temp_text(t),
                (None, Some(g)) => format!("{g:.1}G"),
                (None, None) => String::new(),
            };
        }
        rows.push(RowSpec {
            label: "GPU".to_string(),
            value: pct_text(snap.gpu_pct.map(|v| v as f32)),
            detail,
            fraction: snap.gpu_pct.map(|v| v as f32 / 100.0),
            value_color: util_color(snap.gpu_pct.map(|v| v as f32), &cfg.thresholds),
            bar_color: util_color(snap.gpu_pct.map(|v| v as f32), &cfg.thresholds),
        });
    }
    if cfg.rows.igpu {
        rows.push(RowSpec {
            label: "iGPU".to_string(),
            value: pct_text(snap.igpu_pct.map(|v| v as f32)),
            detail: String::new(),
            fraction: snap.igpu_pct.map(|v| v as f32 / 100.0),
            value_color: util_color(snap.igpu_pct.map(|v| v as f32), &cfg.thresholds),
            bar_color: util_color(snap.igpu_pct.map(|v| v as f32), &cfg.thresholds),
        });
    }
    if cfg.rows.ram {
        rows.push(RowSpec {
            label: "RAM".to_string(),
            value: pct_text(snap.ram_pct),
            detail: if snap.ram_total_gb > 0.0 {
                format!("{:.1}G", snap.ram_used_gb)
            } else {
                String::new()
            },
            fraction: snap.ram_pct.map(|v| v / 100.0),
            value_color: util_color(snap.ram_pct, &cfg.thresholds),
            bar_color: util_color(snap.ram_pct, &cfg.thresholds),
        });
    }
    if cfg.rows.sys_temp {
        if let Some(t) = snap.sys_temp_c {
            rows.push(RowSpec {
                label: "SYS".to_string(),
                value: temp_text(Some(t)),
                detail: String::new(),
                fraction: None,
                value_color: temp_color(Some(t), &cfg.thresholds),
                bar_color: ColorKind::Label,
            });
        }
    }
    if rows.is_empty() {
        rows.push(RowSpec {
            label: "CPU".to_string(),
            value: "—".to_string(),
            detail: String::new(),
            fraction: None,
            value_color: ColorKind::Label,
            bar_color: ColorKind::Label,
        });
    }
    Layout { rows }
}

fn color_of(cfg: &Config, kind: ColorKind, opacity: f32) -> D2D1_COLOR_F {
    let (hex, alpha) = match kind {
        ColorKind::Text => (&cfg.colors.text, opacity.max(0.5)),
        ColorKind::Label => (&cfg.colors.label, 0.9 * opacity),
        ColorKind::Ok => (&cfg.colors.ok, opacity),
        ColorKind::Warn => (&cfg.colors.warn, opacity),
        ColorKind::Crit => (&cfg.colors.crit, opacity),
    };
    let c = util::parse_color_or(hex, [1.0, 1.0, 1.0, 1.0]);
    D2D1_COLOR_F {
        r: c[0],
        g: c[1],
        b: c[2],
        a: (c[3] * alpha).clamp(0.0, 1.0),
    }
}

pub struct Renderer {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    screen_dc: HDC,
    mem_dc: HDC,
    dib: Option<HBITMAP>,
    dib_old: Option<HGDIOBJ>,
    size: (i32, i32),
    label_fmt: Option<IDWriteTextFormat>,
    value_fmt: Option<IDWriteTextFormat>,
    detail_fmt: Option<IDWriteTextFormat>,
    font_key: Option<(String, i32, i32)>,
    pub paint_count: u64,
    pub last_error: Option<String>,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = factory.CreateDCRenderTarget(&props)?;
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x8000_4005u32 as i32,
                )));
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x8000_4005u32 as i32,
                )));
            }
            Ok(Self {
                factory,
                dwrite,
                target,
                screen_dc,
                mem_dc,
                dib: None,
                dib_old: None,
                size: (0, 0),
                label_fmt: None,
                value_fmt: None,
                detail_fmt: None,
                font_key: None,
                paint_count: 0,
                last_error: None,
            })
        }
    }

    fn ensure_fonts(&mut self, family: &str, size_px: f32) -> Result<()> {
        let key = (family.to_string(), (size_px * 10.0) as i32, 0);
        if self.font_key.as_ref() == Some(&key) {
            return Ok(());
        }
        unsafe {
            let family = HSTRING::from(family);
            let locale = HSTRING::from("en-us");
            let value = self.dwrite.CreateTextFormat(
                &family,
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size_px,
                &locale,
            )?;
            value.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            value.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            value.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let label = self.dwrite.CreateTextFormat(
                &family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size_px,
                &locale,
            )?;
            label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            label.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            label.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let detail_size = (size_px - 2.0).max(8.0);
            let detail = self.dwrite.CreateTextFormat(
                &family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                detail_size,
                &locale,
            )?;
            detail.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            detail.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            detail.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            self.value_fmt = Some(value);
            self.label_fmt = Some(label);
            self.detail_fmt = Some(detail);
            self.font_key = Some(key);
        }
        Ok(())
    }

    fn ensure_dib(&mut self, w: i32, h: i32) -> Result<()> {
        if self.size == (w, h) && self.dib.is_some() {
            return Ok(());
        }
        unsafe {
            if let Some(bmp) = self.dib.take() {
                if let Some(old) = self.dib_old.take() {
                    let _ = SelectObject(self.mem_dc, old);
                }
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(self.mem_dc, HGDIOBJ(bmp.0));
            self.dib = Some(bmp);
            self.dib_old = Some(old);
            self.size = (w, h);
        }
        Ok(())
    }

    pub fn paint(
        &mut self,
        hwnd: HWND,
        layout: &Layout,
        cfg: &Config,
        dpi_scale: f32,
        interactive: bool,
    ) -> Result<()> {
        let s = dpi_scale * cfg.scale;
        let (w, h) = layout.pixel_size(cfg, dpi_scale);
        self.ensure_dib(w, h)?;
        let base = (cfg.font.size_dip * s).max(9.0);
        self.ensure_fonts(&cfg.font.family, base)?;
        let opacity = cfg.opacity;
        unsafe {
            let rect = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            self.target.BindDC(self.mem_dc, &rect)?;
            self.target.BeginDraw();
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let transparent = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };
            self.target.Clear(Some(&transparent));

            let bg = util::parse_color_or(&cfg.colors.bg, [0.04, 0.06, 0.08, 1.0]);
            let bg_color = D2D1_COLOR_F {
                r: bg[0],
                g: bg[1],
                b: bg[2],
                a: (bg[3] * 0.80 * opacity).clamp(0.0, 1.0),
            };
            let bg_brush = self.target.CreateSolidColorBrush(&bg_color, None)?;
            let panel = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w as f32,
                    bottom: h as f32,
                },
                radiusX: 8.0 * s,
                radiusY: 8.0 * s,
            };
            self.target.FillRoundedRectangle(&panel, &bg_brush);

            let border_color = if interactive {
                color_of(cfg, ColorKind::Ok, opacity)
            } else {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.09 * opacity,
                }
            };
            let border_brush = self.target.CreateSolidColorBrush(&border_color, None)?;
            self.target
                .DrawRoundedRectangle(&panel, &border_brush, (1.0 * s).max(1.0), None);

            let track_color = util::parse_color_or(&cfg.colors.track, [1.0, 1.0, 1.0, 0.08]);
            let track_color = D2D1_COLOR_F {
                r: track_color[0],
                g: track_color[1],
                b: track_color[2],
                a: (track_color[3] * opacity).clamp(0.0, 1.0),
            };
            let track_brush = self.target.CreateSolidColorBrush(&track_color, None)?;

            let label_fmt = self.label_fmt.as_ref().unwrap().clone();
            let value_fmt = self.value_fmt.as_ref().unwrap().clone();
            let detail_fmt = self.detail_fmt.as_ref().unwrap().clone();

            for (i, row) in layout.rows.iter().enumerate() {
                let top = (PADDING_DIP + i as f32 * ROW_H_DIP) * s;
                let bottom = top + ROW_H_DIP * s;
                let mid = (top + bottom) * 0.5;

                let label_rect = D2D_RECT_F {
                    left: PADDING_DIP * s,
                    top,
                    right: LABEL_RIGHT * s,
                    bottom,
                };
                let label_brush =
                    self.target
                        .CreateSolidColorBrush(&color_of(cfg, ColorKind::Label, opacity), None)?;
                draw_text(
                    &self.target,
                    &row.label,
                    &label_fmt,
                    label_rect,
                    &label_brush,
                )?;

                if let Some(fraction) = row.fraction {
                    let bar_h = BAR_HEIGHT * s;
                    let bar_top = mid - bar_h * 0.5;
                    let track = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: BAR_LEFT * s,
                            top: bar_top,
                            right: (BAR_LEFT + BAR_WIDTH) * s,
                            bottom: bar_top + bar_h,
                        },
                        radiusX: bar_h * 0.5,
                        radiusY: bar_h * 0.5,
                    };
                    self.target.FillRoundedRectangle(&track, &track_brush);
                    let f = fraction.clamp(0.0, 1.0);
                    if f > 0.0 {
                        let fill_w = (BAR_WIDTH * f).max(3.0);
                        let fill = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: BAR_LEFT * s,
                                top: bar_top,
                                right: (BAR_LEFT + fill_w) * s,
                                bottom: bar_top + bar_h,
                            },
                            radiusX: bar_h * 0.5,
                            radiusY: bar_h * 0.5,
                        };
                        let fill_brush = self
                            .target
                            .CreateSolidColorBrush(&color_of(cfg, row.bar_color, opacity), None)?;
                        self.target.FillRoundedRectangle(&fill, &fill_brush);
                    }
                }

                if !row.detail.is_empty() {
                    let detail_rect = D2D_RECT_F {
                        left: DETAIL_LEFT * s,
                        top,
                        right: DETAIL_RIGHT * s,
                        bottom,
                    };
                    let detail_brush = self
                        .target
                        .CreateSolidColorBrush(&color_of(cfg, ColorKind::Label, opacity), None)?;
                    draw_text(
                        &self.target,
                        &row.detail,
                        &detail_fmt,
                        detail_rect,
                        &detail_brush,
                    )?;
                }

                let value_rect = D2D_RECT_F {
                    left: VALUE_LEFT * s,
                    top,
                    right: VALUE_RIGHT * s,
                    bottom,
                };
                let value_brush = self
                    .target
                    .CreateSolidColorBrush(&color_of(cfg, row.value_color, opacity), None)?;
                draw_text(
                    &self.target,
                    &row.value,
                    &value_fmt,
                    value_rect,
                    &value_brush,
                )?;
            }

            self.target.EndDraw(None, None)?;

            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let dst = POINT {
                x: wr.left,
                y: wr.top,
            };
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                Some(self.screen_dc),
                Some(&dst),
                Some(&size),
                Some(self.mem_dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        self.paint_count += 1;
        Ok(())
    }
}

fn draw_text(
    target: &ID2D1DCRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    brush: &ID2D1SolidColorBrush,
) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        target.DrawText(
            &utf16,
            fmt,
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
    Ok(())
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if let Some(bmp) = self.dib.take() {
                if let Some(old) = self.dib_old.take() {
                    let _ = SelectObject(self.mem_dc, old);
                }
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
            let _ = DeleteDC(self.mem_dc);
            let _ = ReleaseDC(None, self.screen_dc);
            let _ = &self.factory;
            let _ = &self.target;
            let _ = &self.dwrite;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::metrics::Snapshot;

    #[test]
    fn layout_has_expected_rows() {
        let cfg = Config::default();
        let snap = Snapshot {
            cpu_pct: Some(41.6),
            ram_pct: Some(61.2),
            ram_used_gb: 9.7,
            ram_total_gb: 15.9,
            gpu_pct: Some(24),
            gpu_temp_c: Some(52),
            vram_used_mb: Some(2048),
            vram_total_mb: Some(4096),
            cpu_temp_c: Some(71.3),
            ..Default::default()
        };
        let layout = build_layout(&snap, &cfg);
        assert_eq!(layout.rows[0].label, "CPU");
        assert_eq!(layout.rows[0].value, "42%");
        assert_eq!(layout.rows[0].detail, "71°C");
        assert_eq!(layout.rows[1].value, "24%");
        assert_eq!(layout.rows[2].label, "RAM");
        assert!(layout.height_dip() > 60.0);
    }

    #[test]
    fn unavailable_metrics_show_dash() {
        let cfg = Config::default();
        let snap = Snapshot::default();
        let layout = build_layout(&snap, &cfg);
        assert_eq!(layout.rows[0].value, "—");
        assert_eq!(layout.rows[1].value, "—");
        assert!(layout.rows[0].fraction.is_none());
    }

    #[test]
    fn repaint_key_changes_with_values() {
        let cfg = Config::default();
        let mut snap = Snapshot {
            cpu_pct: Some(10.0),
            ..Default::default()
        };
        let a = build_layout(&snap, &cfg).repaint_key();
        snap.cpu_pct = Some(50.0);
        let b = build_layout(&snap, &cfg).repaint_key();
        assert_ne!(a, b);
    }

    #[test]
    fn empty_row_config_still_renders_one_row() {
        let mut cfg = Config::default();
        cfg.rows = crate::config::Rows {
            cpu: false,
            gpu: false,
            igpu: false,
            ram: false,
            cpu_temp: false,
            gpu_temp: false,
            sys_temp: false,
            vram: false,
        };
        let layout = build_layout(&Snapshot::default(), &cfg);
        assert_eq!(layout.rows.len(), 1);
    }
}
