//! Elevated sensor bridge: reads CPU package temperature through the PawnIO
//! driver and publishes a small seqlock-protected frame in shared memory.

use std::ffi::c_void;
use std::sync::atomic::{fence, Ordering};
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_WRITE, PAGE_READWRITE,
};
use windows::Win32::System::Threading::CreateMutexW;

use crate::metrics::{
    Frame, FLAG_MODULE_FAILED, FLAG_MSR_FAILED, FLAG_PAWNIO_MISSING, FLAG_VALID, FRAME_MAGIC,
    FRAME_SIZE, FRAME_VERSION, SHM_NAME,
};
use crate::startup;
use crate::util;

const DEVICE_PATH: &str = "\\\\?\\GLOBALROOT\\Device\\PawnIO";
const DEVICE_TYPE: u32 = 41394 << 16;
const IOCTL_LOAD_BINARY: u32 = DEVICE_TYPE | (0x821 << 2);
const IOCTL_EXECUTE: u32 = DEVICE_TYPE | (0x841 << 2);
const MSR_TEMPERATURE_TARGET: u32 = 0x1A2;
const MSR_PACKAGE_THERM_STATUS: u32 = 0x1B1;

static INTEL_MSR_BIN: &[u8] = include_bytes!("../assets/pawnio/IntelMSR.bin");

struct PawnIo {
    handle: HANDLE,
}

impl PawnIo {
    fn open() -> Option<Self> {
        let path = util::wide(DEVICE_PATH);
        unsafe {
            let handle = CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?;
            if handle.is_invalid() {
                return None;
            }
            let mut device = Self { handle };
            if !device.load_module() {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(device)
        }
    }

    fn load_module(&mut self) -> bool {
        unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_LOAD_BINARY,
                Some(INTEL_MSR_BIN.as_ptr() as *const c_void),
                INTEL_MSR_BIN.len() as u32,
                None,
                0,
                None,
                None,
            )
            .is_ok()
        }
    }

    fn read_msr(&self, msr: u32) -> Option<u64> {
        let mut input = [0u8; 40];
        let name = b"ioctl_read_msr";
        input[..name.len()].copy_from_slice(name);
        input[32..40].copy_from_slice(&(msr as u64).to_le_bytes());
        let mut output = [0u8; 8];
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_EXECUTE,
                Some(input.as_ptr() as *const c_void),
                input.len() as u32,
                Some(output.as_mut_ptr() as *mut c_void),
                output.len() as u32,
                Some(&mut returned),
                None,
            )
            .ok()?;
        }
        if returned < 8 {
            return None;
        }
        Some(u64::from_le_bytes(output))
    }
}

impl Drop for PawnIo {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

fn read_temps(device: &PawnIo) -> (Option<f32>, Option<f32>) {
    let tjmax = device
        .read_msr(MSR_TEMPERATURE_TARGET)
        .map(|v| ((v >> 16) & 0xFF) as f32)
        .filter(|v| *v > 0.0 && *v <= 120.0)
        .unwrap_or(100.0);
    let package = device.read_msr(MSR_PACKAGE_THERM_STATUS).and_then(|v| {
        if v & (1 << 31) == 0 {
            return None;
        }
        let readout = ((v >> 16) & 0x7F) as f32;
        let temp = tjmax - readout;
        if (0.0..=125.0).contains(&temp) {
            Some(temp)
        } else {
            None
        }
    });
    (package, Some(tjmax))
}

fn publish(ptr: *mut Frame, seq: &mut u32, flags: u32, package: Option<f32>, tjmax: Option<f32>) {
    let mut frame = Frame::default();
    frame.magic = FRAME_MAGIC;
    frame.version = FRAME_VERSION;
    frame.flags = flags;
    frame.ts_ms = util::now_unix_ms();
    frame.cpu_package_c = package.unwrap_or(0.0);
    frame.cpu_tjmax_c = tjmax.unwrap_or(0.0);
    *seq = seq.wrapping_add(1); // odd: writing
    frame.seq = *seq;
    unsafe {
        ptr.write_volatile(frame);
    }
    fence(Ordering::SeqCst);
    *seq = seq.wrapping_add(1); // even: stable
    frame.seq = *seq;
    unsafe {
        ptr.write_volatile(frame);
    }
    fence(Ordering::SeqCst);
}

pub fn run() -> i32 {
    util::ensure_dirs();
    // Single instance.
    let mutex_name = util::wide("Local\\PulseOverlay.Bridge");
    unsafe {
        if let Ok(mutex) = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mutex);
                return 0;
            }
            // Keep the mutex handle open for the process lifetime; the kernel
            // object is released when the process exits.
            let _ = mutex;
        }
    }

    let shm_name = util::wide(SHM_NAME);
    let mapping = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            FRAME_SIZE as u32,
            PCWSTR(shm_name.as_ptr()),
        )
    };
    let mapping = match mapping {
        Ok(h) => h,
        Err(e) => {
            crate::logging::error(&format!("bridge: cannot create shared memory: {e}"));
            return 2;
        }
    };
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, FRAME_SIZE) };
    if view.Value.is_null() {
        crate::logging::error("bridge: cannot map shared memory");
        return 2;
    }
    let ptr = view.Value as *mut Frame;

    let mut device = PawnIo::open();
    if device.is_none() {
        crate::logging::warn(&format!(
            "bridge: PawnIO device unavailable (installed={})",
            startup::pawnio_installed()
        ));
    } else {
        crate::logging::info("bridge: PawnIO IntelMSR module loaded");
    }
    let mut last_open_attempt = util::now_unix_ms();
    let mut seq = 0u32;
    let mut last_flags = u32::MAX;

    loop {
        if device.is_none() {
            let now = util::now_unix_ms();
            if now.saturating_sub(last_open_attempt) >= 10_000 {
                last_open_attempt = now;
                device = PawnIo::open();
                if device.is_some() {
                    crate::logging::info("bridge: PawnIO device reopened");
                }
            }
        }
        let mut flags = 0u32;
        let mut package = None;
        let mut tjmax = None;
        match &device {
            Some(dev) => {
                let (pkg, tj) = read_temps(dev);
                match pkg {
                    Some(t) => {
                        flags |= FLAG_VALID;
                        package = Some(t);
                        tjmax = tj;
                    }
                    None => flags |= FLAG_MSR_FAILED,
                }
            }
            None => {
                flags |= if startup::pawnio_installed() {
                    FLAG_MODULE_FAILED
                } else {
                    FLAG_PAWNIO_MISSING
                };
            }
        }
        if flags != last_flags {
            crate::logging::info(&format!("bridge: flags=0x{flags:X}"));
            last_flags = flags;
        }
        publish(ptr, &mut seq, flags, package, tjmax);
        std::thread::sleep(Duration::from_millis(1000));
    }
}
