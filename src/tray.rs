//! Tray icon lifecycle (Shell_NotifyIconW).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION, WM_APP};

pub const TRAY_CALLBACK: u32 = WM_APP + 2;
pub const TRAY_ID: u32 = 1;

fn base_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW::default();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    data.uCallbackMessage = TRAY_CALLBACK;
    data
}

fn set_tip(data: &mut NOTIFYICONDATAW, text: &str) {
    data.szTip = [0u16; 128];
    for (dst, src) in data.szTip.iter_mut().zip(text.encode_utf16()).take(127) {
        *dst = src;
    }
}

pub fn add(hwnd: HWND, tooltip: &str, have_permission: bool) -> bool {
    if !have_permission {
        return false;
    }
    let mut data = base_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    match unsafe { LoadIconW(None, IDI_APPLICATION) } {
        Ok(icon) => data.hIcon = icon,
        Err(_) => return false,
    }
    set_tip(&mut data, tooltip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() }
}

pub fn remove(hwnd: HWND, have_permission: bool) {
    if !have_permission {
        return;
    }
    let data = base_data(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

pub fn set_tooltip(hwnd: HWND, tooltip: &str, have_permission: bool) {
    if !have_permission {
        return;
    }
    let mut data = base_data(hwnd);
    data.uFlags = NIF_TIP;
    set_tip(&mut data, tooltip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}
