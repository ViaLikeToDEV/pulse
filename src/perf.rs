//! Performance self-test and diagnostics reporting.

use std::io::Write;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetGuiResources, GetProcessHandleCount, GetProcessTimes, GR_GDIOBJECTS,
    GR_USEROBJECTS,
};

use crate::metrics::{Metrics, SampleOptions};
use crate::util;

fn filetime_now() -> u64 {
    unsafe { filetime_to_u64(GetSystemTimeAsFileTime()) }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

fn process_creation_ft() -> u64 {
    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_ok()
        {
            filetime_to_u64(creation)
        } else {
            0
        }
    }
}

fn process_cpu_seconds() -> (f64, f64) {
    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_ok()
        {
            let cpu = (filetime_to_u64(kernel) + filetime_to_u64(user)) as f64 / 1e7;
            (cpu, filetime_to_u64(creation) as f64 / 1e7)
        } else {
            (0.0, 0.0)
        }
    }
}

pub struct PerfRecorder {
    pub seconds: u32,
    pub out: Option<PathBuf>,
    started: Instant,
    creation_ft: u64,
    pub first_frame_ms: Option<f64>,
    tick_total_us: u128,
    tick_count: u64,
    sample_total_us: u128,
    sample_count: u64,
    pub paints: u64,
}

impl PerfRecorder {
    pub fn new(seconds: u32, out: Option<PathBuf>) -> Self {
        Self {
            seconds: seconds.max(1),
            out,
            started: Instant::now(),
            creation_ft: process_creation_ft(),
            first_frame_ms: None,
            tick_total_us: 0,
            tick_count: 0,
            sample_total_us: 0,
            sample_count: 0,
            paints: 0,
        }
    }

    pub fn mark_first_frame(&mut self) {
        if self.first_frame_ms.is_some() {
            return;
        }
        if self.creation_ft == 0 {
            return;
        }
        let now = filetime_now();
        if now > self.creation_ft {
            self.first_frame_ms = Some((now - self.creation_ft) as f64 / 10_000.0);
        }
    }

    pub fn record_tick(&mut self, micros: u128) {
        self.tick_total_us += micros;
        self.tick_count += 1;
    }

    /// Records one sampler-thread sample duration (may be a one-off GPU wake).
    pub fn record_sample(&mut self, micros: u64) {
        self.sample_total_us += micros as u128;
        self.sample_count += 1;
    }

    pub fn expired(&self) -> bool {
        self.started.elapsed().as_secs() >= self.seconds as u64
    }

    pub fn report(&self) -> String {
        let now_ft = filetime_now();
        let elapsed = if self.creation_ft > 0 && now_ft > self.creation_ft {
            (now_ft - self.creation_ft) as f64 / 1e7
        } else {
            self.started.elapsed().as_secs_f64()
        };
        let (cpu_seconds, _) = process_cpu_seconds();
        let cpu_pct = if elapsed > 0.0 {
            cpu_seconds / elapsed * 100.0
        } else {
            0.0
        };
        let (working_mb, private_mb, handles) = memory_stats();
        let gdi = unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
        let user = unsafe { GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) };
        let avg_tick = if self.tick_count > 0 {
            self.tick_total_us as f64 / self.tick_count as f64
        } else {
            0.0
        };
        let avg_sample = if self.sample_count > 0 {
            self.sample_total_us as f64 / self.sample_count as f64
        } else {
            0.0
        };
        serde_json::json!({
            "ok": true,
            "kind": "perf",
            "version": env!("CARGO_PKG_VERSION"),
            "firstFrameMs": self.first_frame_ms,
            "processUptimeSec": (elapsed * 10.0).round() / 10.0,
            "paintCount": self.paints,
            "tickCount": self.tick_count,
            "avgTickUs": (avg_tick * 10.0).round() / 10.0,
            "avgSampleUs": (avg_sample * 10.0).round() / 10.0,
            "sampleCount": self.sample_count,
            "workingSetMB": (working_mb * 10.0).round() / 10.0,
            "privateMB": (private_mb * 10.0).round() / 10.0,
            "handleCount": handles,
            "gdiObjects": gdi,
            "userObjects": user,
            "cpuPercentOfOneCore": (cpu_pct * 1000.0).round() / 1000.0,
            "pid": std::process::id()
        })
        .to_string()
    }
}

fn memory_stats() -> (f64, f64, u32) {
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let handle = GetCurrentProcess();
        let ok = K32GetProcessMemoryInfo(
            handle,
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
        .as_bool();
        let mb = 1024.0 * 1024.0;
        let (ws, private) = if ok {
            (
                counters.WorkingSetSize as f64 / mb,
                counters.PrivateUsage as f64 / mb,
            )
        } else {
            (0.0, 0.0)
        };
        let mut handles = 0u32;
        let _ = GetProcessHandleCount(handle, &mut handles);
        (ws, private, handles)
    }
}

fn sample_json(snapshot: &crate::metrics::Snapshot) -> serde_json::Value {
    serde_json::json!({
        "cpuPercent": snapshot.cpu_pct,
        "ram": {
            "percent": snapshot.ram_pct,
            "usedGb": (snapshot.ram_used_gb * 100.0).round() / 100.0,
            "totalGb": (snapshot.ram_total_gb * 100.0).round() / 100.0
        },
        "gpu": {
            "name": snapshot.gpu_name,
            "percent": snapshot.gpu_pct,
            "tempC": snapshot.gpu_temp_c,
            "powerW": snapshot.gpu_power_w,
            "vramUsedMb": snapshot.vram_used_mb,
            "vramTotalMb": snapshot.vram_total_mb,
            "source": snapshot.gpu_source
        },
        "igpu": {
            "name": snapshot.igpu_name,
            "percent": snapshot.igpu_pct,
            "source": snapshot.igpu_source
        },
        "temperatures": {
            "cpuPackageC": snapshot.cpu_temp_c,
            "cpuSource": snapshot.cpu_temp_source,
            "sysC": snapshot.sys_temp_c
        },
        "bridge": {
            "flags": snapshot.bridge_flags,
            "ageMs": snapshot.bridge_age_ms
        }
    })
}

/// CLI diagnostics: samples twice (for CPU deltas) and returns JSON.
pub fn diagnostics_json() -> String {
    let mut metrics = Metrics::new();
    metrics.prime();
    let opts = SampleOptions {
        gpu_pdh: true,
        sys_temp: true,
    };
    let t0 = Instant::now();
    let _first = metrics.sample(opts);
    let sample1_us = t0.elapsed().as_micros() as u64;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let t1 = Instant::now();
    let _second = metrics.sample(opts);
    let sample2_us = t1.elapsed().as_micros() as u64;
    std::thread::sleep(std::time::Duration::from_millis(300));
    let t2 = Instant::now();
    let second = metrics.sample(opts);
    let sample3_us = t2.elapsed().as_micros() as u64;
    let adapters: Vec<serde_json::Value> = metrics
        .adapter_list()
        .into_iter()
        .map(|(name, vendor)| serde_json::json!({ "name": name, "vendorId": format!("0x{vendor:04X}") }))
        .collect();
    let (working_mb, private_mb, handles) = memory_stats();
    let value = serde_json::json!({
        "ok": true,
        "kind": "diagnostics",
        "version": env!("CARGO_PKG_VERSION"),
        "process": {
            "pid": std::process::id(),
            "workingSetMB": (working_mb * 10.0).round() / 10.0,
            "privateMB": (private_mb * 10.0).round() / 10.0,
            "handleCount": handles
        },
        "timingsUs": { "sample1": sample1_us, "sample2": sample2_us, "sample3": sample3_us },
        "adapters": adapters,
        "sensors": sample_json(&second)
    });
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string())
}

pub fn emit(text: &str, out: Option<&Path>) {
    if let Some(path) = out {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(path, format!("{text}\n")) {
            let _ = writeln!(std::io::stderr(), "cannot write {}: {e}", path.display());
        }
    }
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let _ = writeln!(lock, "{text}");
    let _ = lock.flush();
}

pub fn diagnose(out: Option<PathBuf>) {
    let report = diagnostics_json();
    emit(&report, out.as_deref());
}

pub fn write_diagnostics_report() -> PathBuf {
    util::ensure_dirs();
    let path = util::app_dir().join("diagnostics.json");
    let mut report = diagnostics_json();
    report.push('\n');
    let _ = std::fs::write(&path, report);
    path
}
