//! Sensor sampling: CPU, RAM, NVIDIA GPU (NVML), any-GPU utilization (PDH),
//! DXGI adapter identification, ACPI thermal zone, and the elevated bridge frame.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, FILETIME, HANDLE, HMODULE, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_DOUBLE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::util;

pub const SHM_NAME: &str = "Local\\PulseOverlay.Sensors.v1";
pub const FRAME_MAGIC: u32 = 0x5053_4C50;
pub const FRAME_VERSION: u32 = 1;
pub const FRAME_SIZE: usize = 128;

pub const FLAG_VALID: u32 = 1 << 0;
pub const FLAG_PAWNIO_MISSING: u32 = 1 << 1;
pub const FLAG_MODULE_FAILED: u32 = 1 << 2;
pub const FLAG_MSR_FAILED: u32 = 1 << 3;

/// Frame shared by the elevated bridge (writer) and the overlay (reader).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub magic: u32,
    pub version: u32,
    pub seq: u32,
    pub flags: u32,
    pub ts_ms: u64,
    pub cpu_package_c: f32,
    pub cpu_tjmax_c: f32,
    pub cpu_power_w: f32,
    pub mb_temp_c: f32,
    pub reserved: [u8; FRAME_SIZE - 40],
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            magic: 0,
            version: 0,
            seq: 0,
            flags: 0,
            ts_ms: 0,
            cpu_package_c: 0.0,
            cpu_tjmax_c: 0.0,
            cpu_power_w: 0.0,
            mb_temp_c: 0.0,
            reserved: [0u8; FRAME_SIZE - 40],
        }
    }
}

const _: [(); FRAME_SIZE] = [(); size_of::<Frame>()];

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cpu_pct: Option<f32>,
    pub ram_pct: Option<f32>,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_name: String,
    pub gpu_pct: Option<u32>,
    pub gpu_temp_c: Option<u32>,
    pub gpu_power_w: Option<f32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    pub igpu_name: String,
    pub igpu_pct: Option<u32>,
    pub cpu_temp_c: Option<f32>,
    pub sys_temp_c: Option<f32>,
    pub bridge_flags: u32,
    pub bridge_age_ms: Option<u64>,
    pub gpu_source: &'static str,
    pub igpu_source: &'static str,
    pub cpu_temp_source: &'static str,
}

// ---------------------------------------------------------------------------
// CPU
// ---------------------------------------------------------------------------

#[derive(Default)]
struct CpuSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    primed: bool,
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

impl CpuSampler {
    fn sample(&mut self) -> Option<f32> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        }
        let (idle, kernel, user) = (
            filetime_to_u64(idle),
            filetime_to_u64(kernel),
            filetime_to_u64(user),
        );
        if !self.primed {
            self.prev_idle = idle;
            self.prev_kernel = kernel;
            self.prev_user = user;
            self.primed = true;
            return None;
        }
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;
        let total = d_kernel.saturating_add(d_user);
        if total == 0 {
            return None;
        }
        let busy = total.saturating_sub(d_idle);
        Some((busy as f64 / total as f64 * 100.0) as f32)
    }

    fn reset(&mut self) {
        self.primed = false;
    }
}

// ---------------------------------------------------------------------------
// RAM
// ---------------------------------------------------------------------------

fn sample_ram() -> (Option<f32>, f32, f32) {
    let mut ms = MEMORYSTATUSEX::default();
    ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms).is_ok() };
    let total = ms.ullTotalPhys as f64;
    let avail = ms.ullAvailPhys as f64;
    let gb = 1024.0 * 1024.0 * 1024.0;
    if !ok || total <= 0.0 {
        return (None, 0.0, 0.0);
    }
    let used = (total - avail).max(0.0);
    let pct = (used / total * 100.0) as f32;
    (
        Some(pct),
        (used / gb) as f32,
        (total / gb) as f32,
    )
}

// ---------------------------------------------------------------------------
// NVML (dynamic)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnInit = unsafe extern "system" fn() -> i32;
type FnShutdown = unsafe extern "system" fn() -> i32;
type FnCount = unsafe extern "system" fn(*mut u32) -> i32;
type FnHandle = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
type FnTemp = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> i32;
type FnUtil = unsafe extern "system" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type FnMem = unsafe extern "system" fn(*mut c_void, *mut NvmlMemory) -> i32;
type FnName = unsafe extern "system" fn(*mut c_void, *mut u8, u32) -> i32;

struct NvmlApi {
    lib: HMODULE,
    init: FnInit,
    shutdown: FnShutdown,
    count: FnCount,
    handle: FnHandle,
    temp: FnTemp,
    util: FnUtil,
    mem: FnMem,
    name: Option<FnName>,
}

#[derive(Clone, Debug, Default)]
struct GpuSample {
    name: String,
    pct: Option<u32>,
    temp_c: Option<u32>,
    power_w: Option<f32>,
    vram_used_mb: Option<u64>,
    vram_total_mb: Option<u64>,
}

struct Nvml {
    api: Option<NvmlApi>,
    handles: Vec<*mut c_void>,
    name: String,
    failures: u32,
}

unsafe fn sym<T: Copy>(lib: HMODULE, name: &str) -> Option<T> {
    let mut bytes: Vec<u8> = name.bytes().collect();
    bytes.push(0);
    let p = GetProcAddress(lib, PCSTR(bytes.as_ptr()))?;
    Some(std::mem::transmute_copy(&p))
}

impl Nvml {
    fn new() -> Self {
        Self {
            api: None,
            handles: Vec::new(),
            name: String::new(),
            failures: 0,
        }
    }

    fn try_init(&mut self) -> bool {
        if self.api.is_some() {
            return true;
        }
        unsafe {
            let wide = util::wide("nvml.dll");
            let lib = match LoadLibraryW(PCWSTR(wide.as_ptr())) {
                Ok(h) => h,
                Err(_) => return false,
            };
            let (Some(init), Some(shutdown), Some(count), Some(handle), Some(temp), Some(util), Some(mem)) = (
                sym::<FnInit>(lib, "nvmlInit_v2"),
                sym::<FnShutdown>(lib, "nvmlShutdown"),
                sym::<FnCount>(lib, "nvmlDeviceGetCount_v2"),
                sym::<FnHandle>(lib, "nvmlDeviceGetHandleByIndex_v2"),
                sym::<FnTemp>(lib, "nvmlDeviceGetTemperature"),
                sym::<FnUtil>(lib, "nvmlDeviceGetUtilizationRates"),
                sym::<FnMem>(lib, "nvmlDeviceGetMemoryInfo"),
            ) else {
                return false;
            };
            let api = NvmlApi {
                lib,
                init,
                shutdown,
                count,
                handle,
                temp,
                util,
                mem,
                name: sym::<FnName>(lib, "nvmlDeviceGetName"),
            };
            if (api.init)() != 0 {
                return false;
            }
            let mut n = 0u32;
            if (api.count)(&mut n) != 0 || n == 0 {
                let _ = (api.shutdown)();
                return false;
            }
            self.handles.clear();
            for i in 0..n.min(8) {
                let mut h: *mut c_void = ptr::null_mut();
                if (api.handle)(i, &mut h) == 0 && !h.is_null() {
                    self.handles.push(h);
                }
            }
            if self.handles.is_empty() {
                let _ = (api.shutdown)();
                return false;
            }
            if let Some(h) = self.handles.first().copied() {
                if let Some(get_name) = api.name {
                    let mut buf = [0u8; 96];
                    if (get_name)(h, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                        self.name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
                    }
                }
            }
            self.api = Some(api);
            self.failures = 0;
            true
        }
    }

    fn shutdown(&mut self) {
        if let Some(api) = self.api.take() {
            unsafe {
                let _ = (api.shutdown)();
                let _ = FreeLibrary(api.lib);
            }
        }
        self.handles.clear();
    }

    fn sample(&mut self) -> Option<GpuSample> {
        if !self.try_init() {
            return None;
        }
        let api = self.api.as_ref()?;
        let h = *self.handles.first()?;
        let mut util = NvmlUtilization::default();
        let mut temp = 0u32;
        let mut mem = NvmlMemory::default();
        let ok_util = {
            let mut rc = unsafe { (api.util)(h, &mut util) };
            if rc != 0 {
                // Idle Optimus GPUs occasionally reject the first call.
                rc = unsafe { (api.util)(h, &mut util) };
            }
            rc == 0
        };
        let ok_temp = unsafe { (api.temp)(h, 0, &mut temp) == 0 };
        let ok_mem = unsafe { (api.mem)(h, &mut mem) == 0 };
        // Note: nvmlDeviceGetPowerUsage can block for hundreds of milliseconds
        // while the discrete GPU is idle, so it is deliberately not polled.
        if !ok_util && !ok_temp && !ok_mem {
            self.failures += 1;
            if self.failures >= 3 {
                self.shutdown();
                self.failures = 0;
            }
            return None;
        }
        self.failures = 0;
        let pct = if ok_util {
            Some(util.gpu.min(100))
        } else if ok_temp || ok_mem {
            // The device answers, so it is simply idle/unavailable for
            // utilization sampling; report 0 rather than a blank.
            Some(0)
        } else {
            None
        };
        Some(GpuSample {
            name: self.name.clone(),
            pct,
            temp_c: ok_temp.then_some(temp),
            power_w: None,
            vram_used_mb: ok_mem.then_some(mem.used / (1024 * 1024)),
            vram_total_mb: ok_mem.then_some(mem.total / (1024 * 1024)),
        })
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------
// DXGI adapters
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct AdapterInfo {
    luid: u64,
    name: String,
    vendor: u32,
    software: bool,
}

fn luid_to_u64(luid: LUID) -> u64 {
    ((luid.HighPart as u64) << 32) | luid.LowPart as u64
}

fn enumerate_adapters() -> Vec<AdapterInfo> {
    let mut out = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = match CreateDXGIFactory1() {
            Ok(f) => f,
            Err(_) => return out,
        };
        let mut i = 0u32;
        while i < 8 {
            let adapter: IDXGIAdapter1 = match factory.EnumAdapters1(i) {
                Ok(a) => a,
                Err(_) => break,
            };
            if let Ok(desc) = adapter.GetDesc1() {
                let end = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..end]);
                let software = desc.VendorId == 0x1414 || desc.Flags & 2 != 0;
                out.push(AdapterInfo {
                    luid: luid_to_u64(desc.AdapterLuid),
                    name,
                    vendor: desc.VendorId,
                    software,
                });
            }
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// PDH: GPU engine utilization + thermal zone
// ---------------------------------------------------------------------------

struct PdhCounter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    path: String,
    next_retry_ms: u64,
}

unsafe fn pwstr_to_string(p: windows::core::PWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    let mut n = 0usize;
    while *p.0.add(n) != 0 {
        n += 1;
        if n > 4096 {
            break;
        }
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p.0, n))
}

fn parse_luid(instance: &str) -> Option<u64> {
    let idx = instance.find("luid_0x")?;
    let rest = &instance[idx + "luid_0x".len()..];
    let mut parts = rest.split('_');
    let hi = u32::from_str_radix(parts.next()?, 16).ok()?;
    let lo = u32::from_str_radix(parts.next()?.trim_start_matches("0x"), 16).ok()?;
    Some(((hi as u64) << 32) | lo as u64)
}

impl PdhCounter {
    fn open(path: &str) -> Self {
        let mut c = Self {
            query: PDH_HQUERY::default(),
            counter: PDH_HCOUNTER::default(),
            path: path.to_string(),
            next_retry_ms: 0,
        };
        c.reopen();
        c
    }

    fn reopen(&mut self) {
        self.close();
        unsafe {
            let mut q = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != 0 {
                self.next_retry_ms = util::now_unix_ms() + 5000;
                return;
            }
            let mut h = PDH_HCOUNTER::default();
            let wide = util::wide(&self.path);
            if PdhAddEnglishCounterW(q, PCWSTR(wide.as_ptr()), 0, &mut h) != 0 {
                let _ = PdhCloseQuery(q);
                self.next_retry_ms = util::now_unix_ms() + 5000;
                return;
            }
            self.query = q;
            self.counter = h;
            let _ = PdhCollectQueryData(q);
        }
    }

    fn close(&mut self) {
        unsafe {
            if !self.query.is_invalid() {
                let _ = PdhCloseQuery(self.query);
            }
        }
        self.query = PDH_HQUERY::default();
        self.counter = PDH_HCOUNTER::default();
    }

    fn collect(&mut self) -> bool {
        if self.query.is_invalid() {
            if util::now_unix_ms() < self.next_retry_ms {
                return false;
            }
            self.reopen();
            if self.query.is_invalid() {
                return false;
            }
            // Prime delta counters.
            unsafe {
                let _ = PdhCollectQueryData(self.query);
            }
        }
        unsafe { PdhCollectQueryData(self.query) == 0 }
    }
    /// Returns (instance name, double value) pairs for a wildcard counter.
    fn array(&mut self) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        if !self.collect() {
            return out;
        }
        unsafe {
            let mut size = 0u32;
            let mut count = 0u32;
            let rc = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                None,
            );
            if rc != PDH_MORE_DATA {
                if rc != 0 {
                    self.reopen();
                }
                return out;
            }
            if size == 0 {
                return out;
            }
            let mut buf = vec![0u8; size as usize];
            let rc = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W),
            );
            if rc != 0 || count == 0 {
                self.reopen();
                return out;
            }
            let items = std::slice::from_raw_parts(
                buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                count as usize,
            );
            for item in items {
                let name = pwstr_to_string(item.szName);
                let value = item.FmtValue.Anonymous.doubleValue;
                if value.is_finite() {
                    out.push((name, value));
                }
            }
        }
        out
    }
}

impl Drop for PdhCounter {
    fn drop(&mut self) {
        self.close();
    }
}

struct GpuPdh {
    engines: PdhCounter,
    thermal: PdhCounter,
}

impl GpuPdh {
    fn new() -> Self {
        Self {
            engines: PdhCounter::open("\\GPU Engine(*engtype_3D)\\Utilization Percentage"),
            thermal: PdhCounter::open("\\Thermal Zone Information(*)\\Temperature"),
        }
    }

    fn gpu_utilization(&mut self) -> HashMap<u64, u32> {
        let mut sums: HashMap<u64, f64> = HashMap::new();
        for (name, value) in self.engines.array() {
            if let Some(luid) = parse_luid(&name) {
                *sums.entry(luid).or_insert(0.0) += value.max(0.0);
            }
        }
        sums.into_iter()
            .map(|(k, v)| (k, v.min(100.0).round() as u32))
            .collect()
    }
    fn sys_temp(&mut self) -> Option<f32> {
        let mut best: Option<f64> = None;
        for (_name, value) in self.thermal.array() {
            // PDH reports the ACPI thermal zone temperature in Kelvin.
            let celsius = value - 273.15;
            if celsius.is_finite() && (0.0..=125.0).contains(&celsius) {
                best = Some(best.map_or(celsius, |b: f64| b.max(celsius)));
            }
        }
        best.map(|v| v as f32)
    }
}

// ---------------------------------------------------------------------------
// Bridge reader
// ---------------------------------------------------------------------------

#[derive(Default)]
struct BridgeReader {
    last: Option<Frame>,
    last_age_ms: Option<u64>,
}

impl BridgeReader {
    fn read(&mut self) {
        self.last = None;
        self.last_age_ms = None;
        unsafe {
            let wide = util::wide(SHM_NAME);
            let h: HANDLE = match OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(wide.as_ptr())) {
                Ok(h) => h,
                Err(_) => return,
            };
            let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, FRAME_SIZE);
            if view.Value.is_null() {
                let _ = CloseHandle(h);
                return;
            }
            let ptr = view.Value as *const Frame;
            let mut frame: Option<Frame> = None;
            for _ in 0..8 {
                let first = ptr.read_volatile();
                if first.magic != FRAME_MAGIC || first.version != FRAME_VERSION {
                    break;
                }
                if first.seq % 2 == 1 {
                    std::hint::spin_loop();
                    continue;
                }
                let second = ptr.read_volatile();
                if second.seq == first.seq {
                    frame = Some(second);
                    break;
                }
            }
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h);
            if let Some(f) = frame {
                let age = util::now_unix_ms().saturating_sub(f.ts_ms);
                self.last_age_ms = Some(age);
                if age <= 5000 {
                    self.last = Some(f);
                }
            }
        }
    }

    fn cpu_temp(&self) -> Option<f32> {
        let f = self.last?;
        if f.flags & FLAG_VALID == 0 {
            return None;
        }
        if f.cpu_package_c.is_finite() && (0.0..=125.0).contains(&f.cpu_package_c) {
            Some(f.cpu_package_c)
        } else {
            None
        }
    }

    fn flags(&self) -> u32 {
        self.last.map(|f| f.flags).unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Facade
// ---------------------------------------------------------------------------

/// Reads a currently valid bridge frame (if any). Used by setup verification.
pub fn bridge_frame(max_age_ms: u64) -> Option<(Frame, u64)> {
    let mut reader = BridgeReader::default();
    reader.read();
    let frame = reader.last?;
    let age = reader.last_age_ms?;
    if age <= max_age_ms.min(5000) {
        Some((frame, age))
    } else {
        None
    }
}

/// Controls which optional (and potentially expensive) sources are sampled.
#[derive(Clone, Copy, Debug, Default)]
pub struct SampleOptions {
    /// Sample the GPU-engine PDH counters (needed for the iGPU row).
    pub gpu_pdh: bool,
    /// Sample the ACPI thermal zone counter.
    pub sys_temp: bool,
}

pub struct Metrics {
    cpu: CpuSampler,
    nvml: Nvml,
    pdh: GpuPdh,
    bridge: BridgeReader,
    adapters: Vec<AdapterInfo>,
    primed: bool,
    pdh_gpu_cache: HashMap<u64, u32>,
    pdh_gpu_last_ms: u64,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            cpu: CpuSampler::default(),
            nvml: Nvml::new(),
            pdh: GpuPdh::new(),
            bridge: BridgeReader::default(),
            adapters: Vec::new(),
            primed: false,
            pdh_gpu_cache: HashMap::new(),
            pdh_gpu_last_ms: 0,
        }
    }

    /// Initializes expensive subsystems. Safe to call after the first paint.
    pub fn prime(&mut self) {
        if self.primed {
            return;
        }
        self.adapters = enumerate_adapters();
        let _ = self.nvml.try_init();
        // One warm-up sample: waking the idle discrete GPU can cost a few
        // hundred milliseconds, so get it out of the way before the timer runs.
        let _ = self.nvml.sample();
        // Prime CPU deltas so the first real sample is meaningful.
        let _ = self.cpu.sample();
        self.primed = true;
    }

    pub fn reset_after_resume(&mut self) {
        self.cpu.reset();
        let _ = self.nvml.sample();
        self.adapters = enumerate_adapters();
        self.pdh_gpu_cache.clear();
        self.pdh_gpu_last_ms = 0;
        self.primed = false;
    }

    pub fn refresh_adapters(&mut self) {
        self.adapters = enumerate_adapters();
    }

    pub fn sample(&mut self, opts: SampleOptions) -> Snapshot {
        if !self.primed {
            self.prime();
        }
        let (ram_pct, ram_used_gb, ram_total_gb) = sample_ram();
        let cpu_pct = self.cpu.sample();
        self.bridge.read();
        let nvml = self.nvml.sample();
        let now = util::now_unix_ms();
        let want_pdh = opts.gpu_pdh || nvml.is_none();
        if want_pdh {
            let stale = now.saturating_sub(self.pdh_gpu_last_ms) >= 2000;
            if stale || self.pdh_gpu_cache.is_empty() {
                self.pdh_gpu_cache = self.pdh.gpu_utilization();
                self.pdh_gpu_last_ms = now;
            }
        }
        let util: HashMap<u64, u32> = if want_pdh {
            self.pdh_gpu_cache.clone()
        } else {
            HashMap::new()
        };
        let sys_temp = if opts.sys_temp {
            self.pdh.sys_temp()
        } else {
            None
        };

        let nvidia = self.adapters.iter().find(|a| a.vendor == 0x10DE);
        let intel = self.adapters.iter().find(|a| a.vendor == 0x8086 && !a.software);

        let (gpu_name, gpu_pct, gpu_temp_c, gpu_power_w, vram_used_mb, vram_total_mb, gpu_source) =
            match &nvml {
                Some(g) => {
                    let name = if !g.name.is_empty() {
                        g.name.clone()
                    } else {
                        nvidia
                            .map(|a| a.name.clone())
                            .unwrap_or_else(|| "GPU".to_string())
                    };
                    (
                        name,
                        g.pct,
                        g.temp_c,
                        g.power_w,
                        g.vram_used_mb,
                        g.vram_total_mb,
                        "nvml",
                    )
                }
                None => {
                    // Fall back to PDH: pick the non-software adapter with the most
                    // utilization, preferring one that is not the Intel iGPU.
                    let mut chosen: Option<(&AdapterInfo, u32)> = None;
                    for a in self.adapters.iter().filter(|a| !a.software) {
                        if let Some(v) = util.get(&a.luid) {
                            let is_intel = a.vendor == 0x8086;
                            let better = match chosen {
                                None => true,
                                Some((cur, _)) => is_intel && cur.vendor != 0x8086,
                            };
                            if better {
                                chosen = Some((a, *v));
                            } else if let Some((cur, cv)) = chosen {
                                if cur.vendor == a.vendor && *v > cv {
                                    chosen = Some((a, *v));
                                }
                            }
                        }
                    }
                    if let Some((a, v)) = chosen {
                        (a.name.clone(), Some(v), None, None, None, None, "pdh")
                    } else {
                        ("GPU".to_string(), None, None, None, None, None, "none")
                    }
                }
            };

        let (igpu_name, igpu_pct, igpu_source) = match intel {
            Some(a) => {
                let pct = util.get(&a.luid).copied();
                (
                    a.name.clone(),
                    pct,
                    if pct.is_some() { "pdh" } else { "none" },
                )
            }
            None => (String::new(), None, "none"),
        };

        let cpu_temp_c = self.bridge.cpu_temp();
        let cpu_temp_source = if cpu_temp_c.is_some() {
            "bridge"
        } else if self.bridge.flags() & FLAG_PAWNIO_MISSING != 0 {
            "pawnio-missing"
        } else if self.bridge.last.is_some() {
            "bridge-error"
        } else {
            "none"
        };

        Snapshot {
            cpu_pct,
            ram_pct,
            ram_used_gb,
            ram_total_gb,
            gpu_name,
            gpu_pct,
            gpu_temp_c,
            gpu_power_w,
            vram_used_mb,
            vram_total_mb,
            igpu_name,
            igpu_pct,
            cpu_temp_c,
            sys_temp_c: sys_temp,
            bridge_flags: self.bridge.flags(),
            bridge_age_ms: self.bridge.last_age_ms,
            gpu_source,
            igpu_source,
            cpu_temp_source,
        }
    }

    pub fn adapter_list(&self) -> Vec<(String, u32)> {
        self.adapters
            .iter()
            .map(|a| (a.name.clone(), a.vendor))
            .collect()
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pdh_instance_names() {
        let n = "pid_6100_luid_0x00000000_0x0001030a_phys_0_eng_0_engtype_3d";
        assert_eq!(parse_luid(n), Some(0x0001_030a));
        let n2 = "pid_9_luid_0x00000001_0x0002abcd_phys_1_eng_2_engtype_3d";
        assert_eq!(parse_luid(n2), Some((1u64 << 32) | 0x0002_abcd));
        assert_eq!(parse_luid("pid_1_engtype_3d"), None);
    }

    #[test]
    fn frame_layout_is_stable() {
        assert_eq!(size_of::<Frame>(), FRAME_SIZE);
        let mut f = Frame::default();
        f.magic = FRAME_MAGIC;
        f.version = FRAME_VERSION;
        f.seq = 2;
        f.ts_ms = 12345;
        f.cpu_package_c = 61.5;
        let bytes = unsafe {
            std::slice::from_raw_parts(&f as *const Frame as *const u8, size_of::<Frame>())
        };
        assert_eq!(&bytes[0..4], &FRAME_MAGIC.to_le_bytes());
        // seq at offset 8, ts at 16, temp at 24.
        assert_eq!(&bytes[8..12], &2u32.to_le_bytes());
        assert_eq!(&bytes[16..24], &12345u64.to_le_bytes());
        assert_eq!(&bytes[24..28], &61.5f32.to_le_bytes());
    }
}
