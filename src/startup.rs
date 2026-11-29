//! Startup registration, PawnIO detection, and the elevated CPU-temperature setup flow.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    REG_SZ, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, SW_HIDE,
    SW_SHOWNORMAL,
};

use crate::metrics;
use crate::util;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "PulseOverlay";
const TASK_NAME: &str = "PulseOverlay-SensorBridge";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn reg_get_sz(root: HKEY, subkey: &str, value: &str, wow64: bool) -> Option<String> {
    let sub = util::wide(subkey);
    let val = util::wide(value);
    let mut flags = RRF_RT_REG_SZ;
    if wow64 {
        flags |= RRF_SUBKEY_WOW6464KEY;
    }
    unsafe {
        let mut size = 0u32;
        let rc = RegGetValueW(
            root,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val.as_ptr()),
            flags,
            None,
            None,
            Some(&mut size),
        );
        if rc != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 2];
        let mut size2 = (buf.len() * 2) as u32;
        let rc = RegGetValueW(
            root,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size2),
        );
        if rc != ERROR_SUCCESS {
            return None;
        }
        let chars = (size2 as usize / 2).min(buf.len());
        let end = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

pub fn autostart_enabled() -> bool {
    reg_get_sz(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, false)
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

pub fn set_autostart(enabled: bool) -> bool {
    let sub = util::wide(RUN_KEY);
    let name = util::wide(RUN_VALUE);
    unsafe {
        if enabled {
            let exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(_) => return false,
            };
            let command = format!("\"{}\" --startup", exe.display());
            let value: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let rc = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0 as u32,
                Some(value.as_ptr() as *const c_void),
                (value.len() * 2) as u32,
            );
            rc == ERROR_SUCCESS
        } else {
            let rc = RegDeleteValueW(HKEY_CURRENT_USER, PCWSTR(name.as_ptr()));
            rc == ERROR_SUCCESS || rc == WIN32_ERROR(2)
        }
    }
}

pub fn pawnio_installed() -> bool {
    reg_get_sz(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PawnIO",
        "DisplayVersion",
        true,
    )
    .is_some()
        || reg_get_sz(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\PawnIO",
            "DisplayVersion",
            false,
        )
        .is_some()
}

fn schtasks(args: &[&str]) -> bool {
    let mut cmd = Command::new("schtasks.exe");
    cmd.args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

pub fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME])
}

pub fn install_task() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let tr = format!("\"{}\" --bridge", exe.display());
    schtasks(&[
        "/Create",
        "/TN",
        TASK_NAME,
        "/TR",
        &tr,
        "/SC",
        "ONLOGON",
        "/RL",
        "HIGHEST",
        "/F",
        "/IT",
    ])
}

pub fn run_task() -> bool {
    schtasks(&["/Run", "/TN", TASK_NAME])
}

pub fn remove_task() -> bool {
    let _ = schtasks(&["/End", "/TN", TASK_NAME]);
    schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])
}

pub fn show_message(text: &str, caption: &str, warning: bool) {
    let text = HSTRING::from(text);
    let caption = HSTRING::from(caption);
    let icon = if warning {
        MB_ICONWARNING
    } else {
        MB_ICONINFORMATION
    };
    unsafe {
        let _ = MessageBoxW(
            None,
            &text,
            &caption,
            MB_OK | icon | MB_SETFOREGROUND,
        );
    }
}

pub fn open_url(url: &str) {
    let op = util::wide("open");
    let url_w = util::wide(url);
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(url_w.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn launch_elevated(args: &str) -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let verb = util::wide("runas");
    let exe_w = util::wide(&exe.to_string_lossy());
    let args_w = util::wide(args);
    let mut info = SHELLEXECUTEINFOW::default();
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = PCWSTR(verb.as_ptr());
    info.lpFile = PCWSTR(exe_w.as_ptr());
    info.lpParameters = PCWSTR(args_w.as_ptr());
    info.nShow = SW_HIDE.0 as i32;
    unsafe {
        if ShellExecuteExW(&mut info).is_err() {
            return false;
        }
        if !info.hProcess.is_invalid() {
            let _ = WaitForSingleObject(info.hProcess, 20_000);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
        }
    }
    true
}

pub fn write_setup_result(ok: bool, message: &str) {
    util::ensure_dirs();
    let value = serde_json::json!({
        "ok": ok,
        "message": message,
        "timeMs": util::now_unix_ms(),
    });
    let _ = std::fs::write(
        util::setup_result_path(),
        serde_json::to_string_pretty(&value).unwrap_or_default(),
    );
}

pub fn read_setup_result() -> Option<(bool, String)> {
    let text = std::fs::read_to_string(util::setup_result_path()).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let ok = value.get("ok")?.as_bool()?;
    let message = value
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some((ok, message))
}

/// Elevated entry point: verify PawnIO, register the logon task, start the helper.
pub fn enable_cpu_temp() -> i32 {
    util::ensure_dirs();
    if !pawnio_installed() {
        write_setup_result(
            false,
            "PawnIO is not installed. Install the signed PawnIO driver, then retry.",
        );
        show_message(
            "CPU package temperature needs the signed PawnIO driver (the same class of driver \
             used by LibreHardwareMonitor).\n\nPawnIO will open in your browser now. Download \
             and run PawnIO_setup.exe, then choose \"Enable CPU temperature\" again.\n\n\
             The overlay itself stays unelevated and works without it.",
            "Pulse - CPU temperature",
            true,
        );
        open_url("https://pawnio.eu");
        return 3;
    }
    if !install_task() {
        write_setup_result(false, "Could not register the logon task.");
        show_message(
            "Pulse could not register the CPU temperature startup task. Windows policy may \
             block scheduled tasks for this account.",
            "Pulse - CPU temperature",
            true,
        );
        return 4;
    }
    let _ = run_task();
    let mut ok = false;
    for _ in 0..30 {
        if metrics::bridge_frame(4000).is_some() {
            ok = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if ok {
        write_setup_result(true, "CPU temperature helper is running.");
        0
    } else {
        write_setup_result(
            false,
            "The helper was registered but has not published a reading yet.",
        );
        show_message(
            "The helper is installed and will start at your next sign-in, but it has not \
             reported a reading yet. CPU temperature will appear automatically once it does.",
            "Pulse - CPU temperature",
            false,
        );
        5
    }
}

pub fn disable_cpu_temp() -> i32 {
    let ok = remove_task();
    if ok {
        write_setup_result(true, "CPU temperature helper removed.");
        0
    } else {
        write_setup_result(false, "Could not remove the CPU temperature task.");
        6
    }
}

/// Overlay-side request. Returns Ok(message) on success.
pub fn request_enable_cpu_temp() -> Result<String, String> {
    let _ = std::fs::remove_file(util::setup_result_path());
    if !launch_elevated("--enable-cpu-temp") {
        return Err("Elevation was cancelled.".to_string());
    }
    match read_setup_result() {
        Some((true, msg)) => Ok(msg),
        Some((false, msg)) => Err(msg),
        None => Err("The setup helper did not report a result.".to_string()),
    }
}

pub fn request_disable_cpu_temp() -> Result<String, String> {
    let _ = std::fs::remove_file(util::setup_result_path());
    if !launch_elevated("--disable-cpu-temp") {
        return Err("Elevation was cancelled.".to_string());
    }
    match read_setup_result() {
        Some((true, msg)) => Ok(msg),
        Some((false, msg)) => Err(msg),
        None => Err("The setup helper did not report a result.".to_string()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuTempState {
    Ready,
    AwaitingData,
    NeedsPawnIo,
    NotInstalled,
}

pub fn cpu_temp_state() -> CpuTempState {
    if metrics::bridge_frame(4000).is_some() {
        CpuTempState::Ready
    } else if !pawnio_installed() {
        CpuTempState::NeedsPawnIo
    } else if task_exists() {
        CpuTempState::AwaitingData
    } else {
        CpuTempState::NotInstalled
    }
}
