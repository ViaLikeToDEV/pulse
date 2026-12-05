//! Win32 layered overlay window, message loop, tray menu and configuration wiring.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, CS_HREDRAW, CS_VREDRAW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongW,
    GetWindowRect, GWL_EXSTYLE, HICON, IDC_ARROW, IsWindowVisible, KillTimer, LoadCursorW,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SendNotifyMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenu, TranslateMessage, HTCAPTION, HTTRANSPARENT, HWND_BROADCAST, HWND_TOPMOST,
    MA_NOACTIVATE, MB_ICONINFORMATION, MB_OK, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MSG, PBT_APMRESUMEAUTOMATIC, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CONTEXTMENU, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_HOTKEY, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WM_NULL, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::{self, Config, Rows};
use crate::hotkey;
use crate::logging;
use crate::metrics::{Metrics, SampleOptions, Snapshot};
use crate::perf;
use crate::render::{build_layout, Layout, Renderer};
use crate::startup;
use crate::theme;
use crate::tray;
use crate::util;

const CLASS_NAME: &str = "PulseOverlayPanel";
const WINDOW_TITLE: &str = "Pulse";
const TIMER_ID: usize = 1;
const HOTKEY_CLICK: i32 = 1;
const HOTKEY_VISIBLE: i32 = 2;
const HOTKEY_RELOAD: i32 = 3;

const CMD_SHOW: u32 = 100;
const CMD_CLICK: u32 = 101;
const CMD_DRAG: u32 = 102;
const CMD_EXIT: u32 = 103;
const CMD_OPEN_CONFIG: u32 = 104;
const CMD_RELOAD: u32 = 105;
const CMD_ABOUT: u32 = 106;
const CMD_ENABLE_CPU: u32 = 107;
const CMD_DISABLE_CPU: u32 = 108;
const CMD_DIAGNOSTICS: u32 = 109;
const CMD_RESET_POS: u32 = 110;
const CMD_STARTUP: u32 = 111;
const CMD_OPACITY: u32 = 200;
const CMD_POLL: u32 = 210;
const CMD_ANCHOR: u32 = 220;
const CMD_ROW: u32 = 230;
const CMD_MONITOR: u32 = 300;

const CMD_DISPLAY_BG: u32 = 120;
const CMD_DISPLAY_MINIMAL: u32 = 121;
const CMD_DISPLAY_HORIZONTAL: u32 = 122;
const CMD_DISPLAY_VERTICAL: u32 = 123;
const CMD_THEME: u32 = 130;

static APP: AtomicPtr<AppState> = AtomicPtr::new(std::ptr::null_mut());

#[derive(Clone)]
struct MonitorEntry {
    name: String,
    work: RECT,
}

/// State shared between the UI thread and the sampler thread.
struct SamplerShared {
    snapshot: Mutex<Snapshot>,
    poll_ms: AtomicU32,
    gpu_pdh: AtomicBool,
    sys_temp: AtomicBool,
    reset: AtomicBool,
    refresh_adapters: AtomicBool,
    stop: AtomicBool,
    last_sample_us: AtomicU64,
    sample_total_us: AtomicU64,
    sample_count: AtomicU64,
}

impl SamplerShared {
    fn new(config: &Config) -> Self {
        Self {
            snapshot: Mutex::new(Snapshot::default()),
            poll_ms: AtomicU32::new(config.poll_ms),
            gpu_pdh: AtomicBool::new(config.rows.igpu),
            sys_temp: AtomicBool::new(config.rows.sys_temp),
            reset: AtomicBool::new(false),
            refresh_adapters: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            last_sample_us: AtomicU64::new(0),
            sample_total_us: AtomicU64::new(0),
            sample_count: AtomicU64::new(0),
        }
    }
}

struct Sampler {
    shared: Arc<SamplerShared>,
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub startup: bool,
    pub perf_seconds: Option<u32>,
    pub out: Option<std::path::PathBuf>,
}

pub struct AppState {
    hwnd: HWND,
    config: Config,
    sampler: Option<Sampler>,
    snapshot: Snapshot,
    layout: Layout,
    renderer: Option<Renderer>,
    last_key: u64,
    click_through: bool,
    dpi_scale: f32,
    tray_added: bool,
    first_frame: bool,
    tick_count: u64,
    taskbar_msg: u32,
    show_msg: u32,
    hotkeys_ok: [bool; 3],
    perf: Option<perf::PerfRecorder>,
    warnings: Vec<String>,
}

fn snapshot_key(snap: &Snapshot, layout: &Layout) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    layout.repaint_key().hash(&mut h);
    snap.cpu_pct.map(|v| (v * 10.0) as i32).hash(&mut h);
    snap.ram_pct.map(|v| (v * 10.0) as i32).hash(&mut h);
    snap.gpu_pct.hash(&mut h);
    snap.igpu_pct.hash(&mut h);
    snap.cpu_temp_c.map(|v| (v * 10.0) as i32).hash(&mut h);
    snap.sys_temp_c.map(|v| (v * 10.0) as i32).hash(&mut h);
    snap.gpu_temp_c.hash(&mut h);
    snap.vram_used_mb.hash(&mut h);
    h.finish()
}

impl AppState {
    fn new(hwnd: HWND, config: Config, warnings: Vec<String>, opts: &RunOptions) -> Self {
        let click_through = config.click_through;
        let perf = opts
            .perf_seconds
            .map(|s| perf::PerfRecorder::new(s, opts.out.clone()));
        Self {
            hwnd,
            config,
            sampler: None,
            snapshot: Snapshot::default(),
            layout: Layout::default(),
            renderer: None,
            last_key: 0,
            click_through,
            dpi_scale: 1.0,
            tray_added: false,
            first_frame: false,
            tick_count: 0,
            taskbar_msg: 0,
            show_msg: 0,
            hotkeys_ok: [false; 3],
            perf,
            warnings,
        }
    }

    fn update_dpi(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        self.dpi_scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    }

    fn render(&mut self, force: bool) {
        if self.renderer.is_none() {
            match Renderer::new() {
                Ok(r) => self.renderer = Some(r),
                Err(e) => {
                    logging::error(&format!("renderer init failed: {e}"));
                    return;
                }
            }
        }
        let key = snapshot_key(&self.snapshot, &self.layout)
            ^ ((self.dpi_scale * 100.0) as u64).rotate_left(17)
            ^ ((self.config.scale * 100.0) as u64).rotate_left(29)
            ^ (self.click_through as u64).rotate_left(41)
            ^ (self.config.display.background as u64).rotate_left(53);
        if !force && key == self.last_key {
            return;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match renderer.paint(
            self.hwnd,
            &self.layout,
            &self.config,
            self.dpi_scale,
            !self.click_through,
        ) {
            Ok(()) => {
                self.last_key = key;
                if !self.first_frame {
                    self.first_frame = true;
                    if let Some(p) = self.perf.as_mut() {
                        p.mark_first_frame();
                    }
                    logging::info("first frame rendered");
                }
                if let Some(p) = self.perf.as_mut() {
                    p.paints += 1;
                }
            }
            Err(e) => {
                if self.renderer.as_ref().map(|r| r.last_error.is_none()).unwrap_or(false) {
                    logging::error(&format!("paint failed: {e}"));
                    if let Some(r) = self.renderer.as_mut() {
                        r.last_error = Some(e.to_string());
                    }
                }
            }
        }
    }

    fn start_sampler(&mut self) {
        let shared = Arc::new(SamplerShared::new(&self.config));
        let thread_shared = shared.clone();
        std::thread::spawn(move || {
            let s = thread_shared;
            let mut metrics = Metrics::new();
            metrics.prime();
            while !s.stop.load(Ordering::Relaxed) {
                if s.reset.swap(false, Ordering::Relaxed) {
                    metrics.reset_after_resume();
                }
                if s.refresh_adapters.swap(false, Ordering::Relaxed) {
                    metrics.refresh_adapters();
                }
                let opts = SampleOptions {
                    gpu_pdh: s.gpu_pdh.load(Ordering::Relaxed),
                    sys_temp: s.sys_temp.load(Ordering::Relaxed),
                };
                let started = Instant::now();
                let snapshot = metrics.sample(opts);
                let us = started.elapsed().as_micros() as u64;
                s.last_sample_us.store(us, Ordering::Relaxed);
                s.sample_total_us.fetch_add(us, Ordering::Relaxed);
                s.sample_count.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut guard) = s.snapshot.lock() {
                    *guard = snapshot;
                }
                let poll = s.poll_ms.load(Ordering::Relaxed).max(100);
                std::thread::sleep(Duration::from_millis(poll as u64));
            }
        });
        self.sampler = Some(Sampler { shared });
    }

    fn tick(&mut self) {
        let started = Instant::now();
        if let Some(sampler) = &self.sampler {
            let shared = &sampler.shared;
            if let Ok(guard) = shared.snapshot.lock() {
                self.snapshot = guard.clone();
            }
            if let Some(p) = self.perf.as_mut() {
                p.record_sample(shared.last_sample_us.load(Ordering::Relaxed));
            }
        }
        self.layout = build_layout(&self.snapshot, &self.config);
        self.render(false);
        self.tick_count = self.tick_count.wrapping_add(1);
        if let Some(p) = self.perf.as_mut() {
            p.record_tick(started.elapsed().as_micros());
            if p.expired() {
                let report = p.report();
                perf::emit(&report, p.out.as_deref());
                unsafe {
                    PostQuitMessage(0);
                }
            }
        }
        if self.tick_count % 5 == 0 {
            let tip = format!(
                "Pulse  CPU {}  GPU {}  RAM {}",
                pct_label(self.snapshot.cpu_pct),
                pct_label(self.snapshot.gpu_pct.map(|v| v as f32)),
                pct_label(self.snapshot.ram_pct)
            );
            tray::set_tooltip(self.hwnd, &tip, self.tray_added);
        }
    }

    fn apply_click_through(&mut self, on: bool, persist: bool) {
        self.click_through = on;
        let style = unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) } as u32;
        let new_style = if on {
            style | WS_EX_TRANSPARENT.0
        } else {
            style & !WS_EX_TRANSPARENT.0
        };
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new_style as isize);
        }
        if persist {
            self.config.click_through = on;
            self.persist();
        }
        self.render(true);
    }

    fn persist(&mut self) {
        if let Err(e) = config::save(&self.config) {
            logging::error(&format!("cannot save settings: {e}"));
        }
    }

    fn restart_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
            let _ = SetTimer(
                Some(self.hwnd),
                TIMER_ID,
                self.config.poll_ms.max(100),
                None,
            );
        }
    }

    fn set_opacity(&mut self, value: f32) {
        self.config.opacity = util::clamp_f32(value, 0.2, 1.0);
        self.persist();
        self.render(true);
    }

    fn set_poll(&mut self, ms: u32) {
        self.config.poll_ms = util::clamp_u32(ms, 100, 10_000);
        self.persist();
        if let Some(sampler) = &self.sampler {
            sampler
                .shared
                .poll_ms
                .store(self.config.poll_ms, Ordering::Relaxed);
        }
        self.restart_timer();
    }

    fn monitors() -> Vec<MonitorEntry> {
        let mut list: Vec<MonitorEntry> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(enum_monitor),
                LPARAM(&mut list as *mut Vec<MonitorEntry> as isize),
            );
        }
        list
    }

    fn current_work_area(&self) -> RECT {
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO::default();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                return info.rcWork;
            }
        }
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }

    fn apply_anchor(&mut self, anchor: &str, monitor_name: Option<&str>) {
        let monitors = Self::monitors();
        let work = monitor_name
            .and_then(|name| monitors.iter().find(|m| m.name == name))
            .map(|m| m.work)
            .unwrap_or_else(|| self.current_work_area());
        let (w, h) = self.layout.pixel_size(&self.config, self.dpi_scale);
        let margin = self.config.position.margin;
        let (x, y) = anchored_position(work, w, h, margin, anchor);
        self.config.position.anchor = anchor.to_string();
        self.config.position.monitor = monitor_name.map(|s| s.to_string());
        self.config.position.x = None;
        self.config.position.y = None;
        self.persist();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.render(true);
    }

    /// Rebuild the layout after a size-affecting change and keep the panel visible.
    fn refit(&mut self) {
        self.layout = build_layout(&self.snapshot, &self.config);
        if self.config.position.x.is_some() || self.config.position.anchor == "custom" {
            self.clamp_into_view();
            self.render(true);
        } else {
            let anchor = self.config.position.anchor.clone();
            let monitor = self.config.position.monitor.clone();
            self.apply_anchor(&anchor, monitor.as_deref());
        }
    }

    fn save_position(&mut self) {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rect) }.is_ok() {
            self.config.position.x = Some(rect.left);
            self.config.position.y = Some(rect.top);
            self.config.position.anchor = "custom".to_string();
            self.persist();
        }
    }

    fn clamp_into_view(&mut self) {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rect) }.is_err() {
            return;
        }
        let monitors = Self::monitors();
        let visible = monitors.iter().any(|m| {
            rect.right > m.work.left
                && rect.left < m.work.right
                && rect.bottom > m.work.top
                && rect.top < m.work.bottom
        });
        if visible {
            return;
        }
        let work = monitors
            .first()
            .map(|m| m.work)
            .unwrap_or(self.current_work_area());
        let w = rect.right - rect.left;
        let margin = self.config.position.margin;
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + margin;
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.config.position.x = Some(x);
        self.config.position.y = Some(y);
        self.persist();
    }

    fn toggle_visible(&mut self) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                self.render(true);
            }
        }
    }

    fn show(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.render(true);
    }

    fn reload_config(&mut self) {
        let outcome = config::load();
        self.warnings = outcome.warnings;
        self.config = outcome.config;
        self.apply_click_through(self.config.click_through, false);
        if let Some(sampler) = &self.sampler {
            sampler
                .shared
                .poll_ms
                .store(self.config.poll_ms, Ordering::Relaxed);
            sampler
                .shared
                .gpu_pdh
                .store(self.config.rows.igpu, Ordering::Relaxed);
            sampler
                .shared
                .sys_temp
                .store(self.config.rows.sys_temp, Ordering::Relaxed);
        }
        self.restart_timer();
        self.update_dpi();
        self.refit();
    }

    fn register_hotkeys(&mut self) {
        let specs = [
            self.config.hotkeys.toggle_click_through.clone(),
            self.config.hotkeys.toggle_overlay.clone(),
            self.config.hotkeys.reload.clone(),
        ];
        for (i, spec) in specs.iter().enumerate() {
            let id = i as i32 + 1;
            match hotkey::parse(spec) {
                Some(hk) => {
                    let ok = unsafe {
                        RegisterHotKey(Some(self.hwnd), id, hk.modifiers, hk.vk).is_ok()
                    };
                    self.hotkeys_ok[i] = ok;
                    if !ok {
                        logging::warn(&format!("hotkey '{spec}' could not be registered"));
                    }
                }
                None => {
                    self.hotkeys_ok[i] = false;
                    logging::warn(&format!("hotkey '{spec}' is not a valid shortcut"));
                }
            }
        }
    }

    fn on_hotkey(&mut self, id: i32) {
        match id {
            HOTKEY_CLICK => {
                let on = !self.click_through;
                self.apply_click_through(on, true);
                if !on {
                    tray::set_tooltip(
                        self.hwnd,
                        "Pulse - drag the panel, then press the hotkey to lock it",
                        self.tray_added,
                    );
                }
            }
            HOTKEY_VISIBLE => self.toggle_visible(),
            HOTKEY_RELOAD => self.reload_config(),
            _ => {}
        }
    }

    fn show_menu(&mut self) {
        let menu = match self.build_menu() {
            Some(m) => m,
            None => return,
        };
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
        }
        let cmd = unsafe {
            let result = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                None,
                self.hwnd,
                None,
            );
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            result.0 as u32
        };
        if cmd != 0 {
            self.handle_command(cmd);
        }
    }

    fn build_menu(&mut self) -> Option<windows::Win32::UI::WindowsAndMessaging::HMENU> {
        let menu = unsafe { CreatePopupMenu() }.ok()?;
        let anchors = [
            ("top-left", "Top-left"),
            ("top-right", "Top-right"),
            ("bottom-left", "Bottom-left"),
            ("bottom-right", "Bottom-right"),
            ("center-top", "Center-top"),
        ];
        unsafe {
            append(menu, MF_STRING, CMD_SHOW, if self.is_visible() { "Hide overlay" } else { "Show overlay" });
            append_checked(menu, CMD_CLICK, "Click-through", self.click_through);
            append(menu, MF_STRING, CMD_DRAG, "Drag position (unlocks mouse)");
            append(menu, MF_SEPARATOR, 0, "");
            // Opacity
            let opacity_menu = CreatePopupMenu().ok()?;
            for (i, v) in [40u32, 55, 70, 85, 100].iter().enumerate() {
                append_checked(
                    opacity_menu,
                    CMD_OPACITY + i as u32,
                    &format!("{v}%"),
                    (self.config.opacity * 100.0).round() as u32 == *v,
                );
            }
            append_submenu(menu, opacity_menu, "Opacity");
            // Poll rate
            let poll_menu = CreatePopupMenu().ok()?;
            for (i, v) in [100u32, 250, 500, 1000, 2000, 5000].iter().enumerate() {
                append_checked(
                    poll_menu,
                    CMD_POLL + i as u32,
                    &format!("{} ms", v),
                    self.config.poll_ms == *v,
                );
            }
            append_submenu(menu, poll_menu, "Update rate");
            // Position
            let pos_menu = CreatePopupMenu().ok()?;
            for (i, (key, label)) in anchors.iter().enumerate() {
                append_checked(
                    pos_menu,
                    CMD_ANCHOR + i as u32,
                    label,
                    self.config.position.x.is_none() && self.config.position.anchor == *key,
                );
            }
            append(pos_menu, MF_STRING, CMD_RESET_POS, "Reset to top-right");
            let monitors = Self::monitors();
            if monitors.len() > 1 {
                append(pos_menu, MF_SEPARATOR, 0, "");
                for (i, m) in monitors.iter().enumerate() {
                    let label = format!("Move to {}", m.name);
                    append(pos_menu, MF_STRING, CMD_MONITOR + i as u32, &label);
                }
            }
            append_submenu(menu, pos_menu, "Position");
            // Rows
            let rows_menu = CreatePopupMenu().ok()?;
            let row_items: [(&str, bool); 8] = [
                ("CPU", self.config.rows.cpu),
                ("GPU", self.config.rows.gpu),
                ("iGPU", self.config.rows.igpu),
                ("RAM", self.config.rows.ram),
                ("CPU temperature", self.config.rows.cpu_temp),
                ("GPU temperature", self.config.rows.gpu_temp),
                ("VRAM", self.config.rows.vram),
                ("SYS temperature", self.config.rows.sys_temp),
            ];
            for (i, (label, checked)) in row_items.iter().enumerate() {
                append_checked(rows_menu, CMD_ROW + i as u32, label, *checked);
            }
            append_submenu(menu, rows_menu, "Rows");
            // Display
            let display_menu = CreatePopupMenu().ok()?;
            append_checked(
                display_menu,
                CMD_DISPLAY_BG,
                "Background",
                self.config.display.background,
            );
            append_checked(
                display_menu,
                CMD_DISPLAY_MINIMAL,
                "Minimal display (no bars)",
                self.config.display.minimal,
            );
            append(display_menu, MF_SEPARATOR, 0, "");
            append_checked(
                display_menu,
                CMD_DISPLAY_HORIZONTAL,
                "Horizontal (one line)",
                self.config.display.orientation == "horizontal",
            );
            append_checked(
                display_menu,
                CMD_DISPLAY_VERTICAL,
                "Vertical (one per line)",
                self.config.display.orientation == "vertical",
            );
            append_submenu(menu, display_menu, "Display");
            // Style
            let style_menu = CreatePopupMenu().ok()?;
            let active = theme::active(&self.config);
            for (i, t) in theme::THEMES.iter().enumerate() {
                append_checked(
                    style_menu,
                    CMD_THEME + i as u32,
                    t.label,
                    active.map(|a| a.id) == Some(t.id),
                );
            }
            append(style_menu, MF_SEPARATOR, 0, "");
            let custom_flags = if active.is_none() {
                MF_STRING | MF_GRAYED | MF_CHECKED
            } else {
                MF_STRING | MF_GRAYED
            };
            append(style_menu, custom_flags, 0, "Custom (edit settings.json)");
            append(style_menu, MF_STRING, CMD_OPEN_CONFIG, "Open settings file");
            append_submenu(menu, style_menu, "Style");
            append(menu, MF_SEPARATOR, 0, "");
            // CPU temperature helper
            let cpu_menu = CreatePopupMenu().ok()?;
            let state = startup::cpu_temp_state();
            let status = match state {
                startup::CpuTempState::Ready => "Status: running",
                startup::CpuTempState::AwaitingData => "Status: waiting for first reading",
                startup::CpuTempState::NeedsPawnIo => "Status: PawnIO driver not installed",
                startup::CpuTempState::NotInstalled => "Status: not enabled",
            };
            append(cpu_menu, MF_STRING | MF_GRAYED, 0, status);
            append(cpu_menu, MF_SEPARATOR, 0, "");
            append(cpu_menu, MF_STRING, CMD_ENABLE_CPU, "Enable CPU temperature...");
            let can_disable = matches!(state, startup::CpuTempState::AwaitingData | startup::CpuTempState::Ready);
            append(
                cpu_menu,
                if can_disable { MF_STRING } else { MF_STRING | MF_GRAYED },
                CMD_DISABLE_CPU,
                "Disable helper",
            );
            append_submenu(menu, cpu_menu, "CPU temperature");
            append_checked(menu, CMD_STARTUP, "Start with Windows", startup::autostart_enabled());
            append(menu, MF_STRING, CMD_OPEN_CONFIG, "Open settings file");
            append(menu, MF_STRING, CMD_RELOAD, "Reload settings");
            append(menu, MF_STRING, CMD_DIAGNOSTICS, "Save diagnostics report");
            append(menu, MF_SEPARATOR, 0, "");
            append(menu, MF_STRING, CMD_ABOUT, "About Pulse");
            append(menu, MF_STRING, CMD_EXIT, "Exit");
        }
        Some(menu)
    }

    fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn handle_command(&mut self, cmd: u32) {
        match cmd {
            CMD_SHOW => self.toggle_visible(),
            CMD_CLICK => {
                let on = !self.click_through;
                self.apply_click_through(on, true);
            }
            CMD_DRAG => {
                self.apply_click_through(false, true);
                tray::set_tooltip(
                    self.hwnd,
                    "Pulse - drag the panel, then re-enable click-through",
                    self.tray_added,
                );
            }
            CMD_DISPLAY_BG => {
                self.config.display.background = !self.config.display.background;
                self.persist();
                self.render(true);
            }
            CMD_DISPLAY_MINIMAL => {
                self.config.display.minimal = !self.config.display.minimal;
                self.persist();
                self.refit();
            }
            CMD_DISPLAY_HORIZONTAL => {
                self.config.display.orientation = "horizontal".to_string();
                self.persist();
                self.refit();
            }
            CMD_DISPLAY_VERTICAL => {
                self.config.display.orientation = "vertical".to_string();
                self.persist();
                self.refit();
            }
            CMD_EXIT => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            CMD_OPEN_CONFIG => {
                util::ensure_dirs();
                if !util::config_path().exists() {
                    self.persist();
                }
                let op = util::wide("open");
                let path = util::wide(&util::config_path().to_string_lossy());
                unsafe {
                    ShellExecuteW(
                        None,
                        PCWSTR(op.as_ptr()),
                        PCWSTR(path.as_ptr()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
            }
            CMD_RELOAD => self.reload_config(),
            CMD_ABOUT => {
                let text = format!(
                    "Pulse {} - lightweight resource overlay\n\n\
                     Shortcuts:\n  {}\n  {}\n  {}\n\n\
                     Click-through is on by default: mouse input passes to the window below.\n\
                     Press the click-through hotkey to drag the panel.\n\n\
                     Settings: {}",
                    env!("CARGO_PKG_VERSION"),
                    self.config.hotkeys.toggle_click_through,
                    self.config.hotkeys.toggle_overlay,
                    self.config.hotkeys.reload,
                    util::config_path().display()
                );
                let text = HSTRING::from(text);
                let caption = HSTRING::from("About Pulse");
                unsafe {
                    let _ = MessageBoxW(None, &text, &caption, MB_OK | MB_ICONINFORMATION);
                }
            }
            CMD_ENABLE_CPU => match startup::request_enable_cpu_temp() {
                Ok(msg) => {
                    logging::info(&format!("cpu temp setup: {msg}"));
                    self.tick();
                }
                Err(err) => startup::show_message(&err, "Pulse - CPU temperature", true),
            },
            CMD_DISABLE_CPU => match startup::request_disable_cpu_temp() {
                Ok(msg) => logging::info(&format!("cpu temp disable: {msg}")),
                Err(err) => startup::show_message(&err, "Pulse - CPU temperature", true),
            },
            CMD_DIAGNOSTICS => {
                let path = perf::write_diagnostics_report();
                let text = format!(
                    "Diagnostics saved to:\n{}\n\nInclude this file when reporting issues.",
                    path.display()
                );
                let text = HSTRING::from(text);
                let caption = HSTRING::from("Pulse diagnostics");
                unsafe {
                    let _ = MessageBoxW(None, &text, &caption, MB_OK | MB_ICONINFORMATION);
                }
            }
            CMD_RESET_POS => self.apply_anchor("top-right", None),
            CMD_STARTUP => {
                let on = !startup::autostart_enabled();
                startup::set_autostart(on);
                self.config.start_with_windows = on;
                self.persist();
            }
            c if (CMD_OPACITY..CMD_OPACITY + 10).contains(&c) => {
                let values = [0.40f32, 0.55, 0.70, 0.85, 1.00];
                if let Some(v) = values.get((c - CMD_OPACITY) as usize) {
                    self.set_opacity(*v);
                }
            }
            c if (CMD_POLL..CMD_POLL + 10).contains(&c) => {
                let values = [100u32, 250, 500, 1000, 2000, 5000];
                if let Some(v) = values.get((c - CMD_POLL) as usize) {
                    self.set_poll(*v);
                }
            }
            c if (CMD_ANCHOR..CMD_ANCHOR + 10).contains(&c) => {
                let anchors = ["top-left", "top-right", "bottom-left", "bottom-right", "center-top"];
                if let Some(a) = anchors.get((c - CMD_ANCHOR) as usize) {
                    self.apply_anchor(a, None);
                }
            }
            c if (CMD_ROW..CMD_ROW + 10).contains(&c) => {
                let mut rows: Rows = self.config.rows.clone();
                match (c - CMD_ROW) as usize {
                    0 => rows.cpu = !rows.cpu,
                    1 => rows.gpu = !rows.gpu,
                    2 => rows.igpu = !rows.igpu,
                    3 => rows.ram = !rows.ram,
                    4 => rows.cpu_temp = !rows.cpu_temp,
                    5 => rows.gpu_temp = !rows.gpu_temp,
                    6 => rows.vram = !rows.vram,
                    7 => rows.sys_temp = !rows.sys_temp,
                    _ => {}
                }
                self.config.rows = rows;
                self.persist();
                if let Some(sampler) = &self.sampler {
                    sampler
                        .shared
                        .gpu_pdh
                        .store(self.config.rows.igpu, Ordering::Relaxed);
                    sampler
                        .shared
                        .sys_temp
                        .store(self.config.rows.sys_temp, Ordering::Relaxed);
                }
                self.refit();
            }
            c if (CMD_THEME..CMD_THEME + 10).contains(&c) => {
                if let Some(theme) = theme::THEMES.get((c - CMD_THEME) as usize) {
                    theme::apply(&mut self.config, theme);
                    self.persist();
                    self.render(true);
                }
            }
            c if c >= CMD_MONITOR => {
                let monitors = Self::monitors();
                if let Some(m) = monitors.get((c - CMD_MONITOR) as usize) {
                    let name = m.name.clone();
                    self.apply_anchor("top-right", Some(&name));
                }
            }
            _ => {}
        }
    }
}

fn pct_label(v: Option<f32>) -> String {
    match v {
        Some(p) => format!("{}%", p.round() as i32),
        None => "—".to_string(),
    }
}

unsafe fn append(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS,
    id: u32,
    text: &str,
) {
    let label = HSTRING::from(text);
    let _ = AppendMenuW(menu, flags, id as usize, &label);
}

unsafe fn append_checked(
    menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    id: u32,
    text: &str,
    checked: bool,
) {
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    append(menu, flags, id, text);
}

unsafe fn append_submenu(
    parent: windows::Win32::UI::WindowsAndMessaging::HMENU,
    submenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    text: &str,
) {
    let label = HSTRING::from(text);
    let _ = AppendMenuW(parent, MF_POPUP, submenu.0 as usize, &label);
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data.0 as *mut Vec<MonitorEntry>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut MONITORINFO).as_bool() {
        let end = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        list.push(MonitorEntry {
            name: String::from_utf16_lossy(&info.szDevice[..end]),
            work: info.monitorInfo.rcWork,
        });
    }
    BOOL(1)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let app_ptr = APP.load(Ordering::Acquire);
    if !app_ptr.is_null() {
        let app = &mut *app_ptr;
        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_ID {
                    app.tick();
                    return LRESULT(0);
                }
            }
            WM_HOTKEY => {
                app.on_hotkey(wparam.0 as i32);
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                if app.click_through {
                    return LRESULT(HTTRANSPARENT as isize);
                }
                return LRESULT(HTCAPTION as isize);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_EXITSIZEMOVE => {
                app.save_position();
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                if !app.click_through {
                    app.show_menu();
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                app.update_dpi();
                app.refit();
                return LRESULT(0);
            }
            WM_DISPLAYCHANGE => {
                app.clamp_into_view();
                if let Some(sampler) = &app.sampler {
                    sampler
                        .shared
                        .refresh_adapters
                        .store(true, Ordering::Relaxed);
                }
                app.render(true);
                return LRESULT(0);
            }
            WM_POWERBROADCAST => {
                if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                    if let Some(sampler) = &app.sampler {
                        sampler.shared.reset.store(true, Ordering::Relaxed);
                    }
                    app.render(true);
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                tray::remove(hwnd, app.tray_added);
                unsafe {
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        if msg == tray::TRAY_CALLBACK {
            match lparam.0 as u32 {
                WM_CONTEXTMENU | WM_RBUTTONUP | WM_LBUTTONUP => {
                    app.show_menu();
                }
                _ => {}
            }
            return LRESULT(0);
        }
        if app.taskbar_msg != 0 && msg == app.taskbar_msg {
            app.tray_added = tray::add(hwnd, "Pulse", true);
            return LRESULT(0);
        }
        if app.show_msg != 0 && msg == app.show_msg {
            app.show();
            return LRESULT(0);
        }
    } else if msg == WM_DESTROY {
        unsafe {
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn wide(text: &str) -> Vec<u16> {
    util::wide(text)
}

fn anchored_position(work: RECT, w: i32, h: i32, margin: i32, anchor: &str) -> (i32, i32) {
    let (x, y) = match anchor {
        "top-left" => (work.left + margin, work.top + margin),
        "bottom-left" => (work.left + margin, work.bottom - h - margin),
        "bottom-right" => (work.right - w - margin, work.bottom - h - margin),
        "center-top" => (work.left + (work.right - work.left - w) / 2, work.top + margin),
        _ => (work.right - w - margin, work.top + margin),
    };
    let min_x = work.left + margin;
    let max_x = (work.right - w - margin).max(min_x);
    let min_y = work.top + margin;
    let max_y = (work.bottom - h - margin).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

fn initial_position(config: &Config, w: i32, h: i32) -> (i32, i32) {
    let monitors = AppState::monitors();
    if let (Some(x), Some(y)) = (config.position.x, config.position.y) {
        let visible = monitors.iter().any(|m| {
            x + w > m.work.left
                && x < m.work.right
                && y + h > m.work.top
                && y < m.work.bottom
        });
        if visible {
            return (x, y);
        }
    }
    let work = config
        .position
        .monitor
        .as_ref()
        .and_then(|name| monitors.iter().find(|m| &m.name == name))
        .map(|m| m.work)
        .or_else(|| monitors.first().map(|m| m.work))
        .unwrap_or(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
    let margin = config.position.margin.clamp(0, 400);
    anchored_position(work, w, h, margin, &config.position.anchor)
}

pub fn run(opts: RunOptions) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    util::ensure_dirs();
    let outcome = config::load();
    for warning in &outcome.warnings {
        logging::warn(warning);
    }
    logging::info(&format!(
        "Pulse {} starting (startup={}, perf={:?})",
        env!("CARGO_PKG_VERSION"),
        opts.startup,
        opts.perf_seconds
    ));

    // Single instance: ask the running overlay to show itself.
    let mutex_name = wide("Local\\PulseOverlay.Instance");
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
    if let Ok(handle) = mutex {
        if unsafe { windows::Win32::Foundation::GetLastError() }
            == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
        {
            let show_name = wide("PulseOverlay.Show");
            let msg = unsafe { RegisterWindowMessageW(PCWSTR(show_name.as_ptr())) };
            unsafe {
                let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            return 0;
        }
        let _ = handle;
    }

    let instance = match unsafe { GetModuleHandleW(None) } {
        Ok(h) => h,
        Err(e) => {
            logging::error(&format!("GetModuleHandleW failed: {e}"));
            return 2;
        }
    };
    let class_name = wide(CLASS_NAME);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance.into(),
        hIcon: HICON::default(),
        hCursor: cursor,
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        hIconSm: HICON::default(),
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        logging::error("RegisterClassExW failed");
        return 2;
    }

    let title = wide(WINDOW_TITLE);
    let mut ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
    if outcome.config.click_through {
        ex_style |= WS_EX_TRANSPARENT;
    }
    let probes = AppState::monitors();
    let default_work = probes
        .first()
        .map(|m| m.work)
        .unwrap_or(RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        });
    let boot_layout = build_layout(&Snapshot::default(), &outcome.config);
    let (initial_w, initial_h) = boot_layout.pixel_size(&outcome.config, 1.0);
    let (x, y) = initial_position(&outcome.config, initial_w, initial_h);
    let _ = default_work;
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            x,
            y,
            initial_w,
            initial_h,
            None,
            None,
            Some(instance.into()),
            None,
        )
    } {
        Ok(h) => h,
        Err(e) => {
            logging::error(&format!("CreateWindowExW failed: {e}"));
            return 2;
        }
    };

    let mut app = Box::new(AppState::new(
        hwnd,
        outcome.config.clone(),
        outcome.warnings.clone(),
        &opts,
    ));
    app.hwnd = hwnd;
    app.update_dpi();
    app.layout = build_layout(&app.snapshot, &app.config);
    let (w, h) = app.layout.pixel_size(&app.config, app.dpi_scale);
    let (x, y) = initial_position(&app.config, w, h);
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
    app.taskbar_msg = unsafe {
        let name = wide("TaskbarCreated");
        RegisterWindowMessageW(PCWSTR(name.as_ptr()))
    };
    app.show_msg = unsafe {
        let name = wide("PulseOverlay.Show");
        RegisterWindowMessageW(PCWSTR(name.as_ptr()))
    };
    APP.store(&mut *app as *mut AppState, Ordering::Release);

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    // First paint shows placeholders while expensive subsystems initialize.
    app.render(true);
    app.start_sampler();
    app.restart_timer();
    app.register_hotkeys();
    app.tray_added = tray::add(hwnd, "Pulse", true);

    let mut msg = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if result.0 == -1 || result.0 == 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    APP.store(std::ptr::null_mut(), Ordering::Release);
    for id in [HOTKEY_CLICK, HOTKEY_VISIBLE, HOTKEY_RELOAD] {
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
    }
    drop(app);
    0
}
