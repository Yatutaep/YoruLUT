use crate::config::Config;
use crate::d2d::to_wide;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible,
};
use windows::core::{PCSTR, PCWSTR};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeSlot {
    Day,
    Evening,
    Night,
}

#[derive(Debug, Clone, Copy)]
pub struct LocalTimestamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[repr(C)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[repr(C)]
struct SystemPowerStatusWin {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

pub fn local_timestamp() -> LocalTimestamp {
    type GetLocalTimeFn = unsafe extern "system" fn(*mut SystemTimeWin);
    unsafe {
        let mut st: SystemTimeWin = zeroed();
        let k32 = to_wide("kernel32.dll");
        if let Ok(hmod) = GetModuleHandleW(PCWSTR(k32.as_ptr())) {
            if let Some(p) = GetProcAddress(hmod, PCSTR(b"GetLocalTime\0".as_ptr())) {
                let func: GetLocalTimeFn = std::mem::transmute(p);
                func(&mut st);
                return LocalTimestamp {
                    year: st.year,
                    month: st.month,
                    day: st.day,
                    hour: (st.hour as u8).min(23),
                    minute: (st.minute as u8).min(59),
                    second: (st.second as u8).min(59),
                };
            }
        }
    }
    LocalTimestamp {
        year: 2026,
        month: 1,
        day: 1,
        hour: 12,
        minute: 0,
        second: 0,
    }
}

pub fn is_on_battery() -> bool {
    type GetSystemPowerStatusFn = unsafe extern "system" fn(*mut SystemPowerStatusWin) -> i32;
    unsafe {
        let mut sps: SystemPowerStatusWin = zeroed();
        let k32 = to_wide("kernel32.dll");
        if let Ok(hmod) = GetModuleHandleW(PCWSTR(k32.as_ptr())) {
            if let Some(p) = GetProcAddress(hmod, PCSTR(b"GetSystemPowerStatus\0".as_ptr())) {
                let func: GetSystemPowerStatusFn = std::mem::transmute(p);
                if func(&mut sps) != 0 {
                    // ac_line_status == 0 means Offline (running on battery); 128/255 means no battery / unknown
                    return sps.ac_line_status == 0 && sps.battery_flag != 128;
                }
            }
        }
    }
    false
}

pub fn time_slot_for_hour(
    hour: u8,
    day_start: u8,
    evening_start: u8,
    night_start: u8,
) -> TimeSlot {
    let h = hour % 24;
    let d = day_start % 24;
    let e = evening_start % 24;
    let n = night_start % 24;

    if d < e && e < n {
        if h >= d && h < e {
            TimeSlot::Day
        } else if h >= e && h < n {
            TimeSlot::Evening
        } else {
            TimeSlot::Night
        }
    } else if in_wrap_range(h, d, e) {
        TimeSlot::Day
    } else if in_wrap_range(h, e, n) {
        TimeSlot::Evening
    } else {
        TimeSlot::Night
    }
}

fn in_wrap_range(h: u8, start: u8, end: u8) -> bool {
    if start < end {
        h >= start && h < end
    } else if start > end {
        h >= start || h < end
    } else {
        false
    }
}

pub fn schedule_preset_for_slot<'a>(cfg: &'a Config, slot: TimeSlot) -> &'a str {
    match slot {
        TimeSlot::Day => &cfg.day_preset,
        TimeSlot::Evening => &cfg.evening_preset,
        TimeSlot::Night => &cfg.night_preset,
    }
}

pub fn matches_app_pattern(exe_name: &str, pattern: &str) -> bool {
    let exe = exe_name.trim().to_ascii_lowercase();
    let pat = pattern.trim().to_ascii_lowercase();
    if exe.is_empty() || pat.is_empty() {
        return false;
    }
    let exe_stem = exe.strip_suffix(".exe").unwrap_or(&exe);
    let pat_stem = pat.strip_suffix(".exe").unwrap_or(&pat);
    exe == pat || exe_stem == pat_stem || exe.contains(&pat)
}

#[derive(Debug, Clone, Default)]
pub struct ForegroundProbe {
    pub is_own_process: bool,
    pub exe_name: Option<String>,
    pub is_fullscreen: bool,
}

pub fn probe_foreground_window() -> ForegroundProbe {
    unsafe {
        let fg: HWND = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return ForegroundProbe::default();
        }

        let self_pid = GetCurrentProcessId();
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return ForegroundProbe::default();
        }
        if pid == self_pid {
            return ForegroundProbe {
                is_own_process: true,
                exe_name: None,
                is_fullscreen: false,
            };
        }

        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(fg, &mut cls_buf);
        let cls = if clen > 0 {
            String::from_utf16_lossy(&cls_buf[..clen as usize])
        } else {
            String::new()
        };

        let is_shell_desktop = matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        );

        let exe_name = process_exe_name(pid);
        let is_fullscreen = if is_shell_desktop {
            false
        } else {
            is_hwnd_fullscreen(fg)
        };

        ForegroundProbe {
            is_own_process: false,
            exe_name,
            is_fullscreen,
        }
    }
}

fn is_hwnd_fullscreen(hwnd: HWND) -> bool {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return false;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w < 640 || h < 480 {
            return false;
        }
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        rc.left <= m.left + 2
            && rc.top <= m.top + 2
            && rc.right >= m.right - 2
            && rc.bottom >= m.bottom - 2
    }
}

fn process_exe_name(pid: u32) -> Option<String> {
    type OpenProcessFn = unsafe extern "system" fn(u32, i32, u32) -> *mut c_void;
    type QueryFullProcessImageNameWFn =
        unsafe extern "system" fn(*mut c_void, u32, *mut u16, *mut u32) -> i32;
    type CloseHandleFn = unsafe extern "system" fn(*mut c_void) -> i32;

    unsafe {
        let k32 = to_wide("kernel32.dll");
        let hmod = GetModuleHandleW(PCWSTR(k32.as_ptr())).ok()?;
        let open_p: OpenProcessFn = std::mem::transmute(
            GetProcAddress(hmod, PCSTR(b"OpenProcess\0".as_ptr()))?,
        );
        let query_p: QueryFullProcessImageNameWFn = std::mem::transmute(
            GetProcAddress(hmod, PCSTR(b"QueryFullProcessImageNameW\0".as_ptr()))?,
        );
        let close_p: CloseHandleFn = std::mem::transmute(
            GetProcAddress(hmod, PCSTR(b"CloseHandle\0".as_ptr()))?,
        );

        // PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
        let proc_h = open_p(0x1000, 0, pid);
        if proc_h.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = query_p(proc_h, 0, buf.as_mut_ptr(), &mut len) != 0;
        let _ = close_p(proc_h);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_time_slots_cleanly() {
        assert_eq!(time_slot_for_hour(10, 7, 18, 22), TimeSlot::Day);
        assert_eq!(time_slot_for_hour(19, 7, 18, 22), TimeSlot::Evening);
        assert_eq!(time_slot_for_hour(23, 7, 18, 22), TimeSlot::Night);
        assert_eq!(time_slot_for_hour(3, 7, 18, 22), TimeSlot::Night);
    }

    #[test]
    fn matches_app_patterns_case_insensitively() {
        assert!(matches_app_pattern("Photoshop.exe", "photoshop.exe"));
        assert!(matches_app_pattern("Photoshop.exe", "photoshop"));
        assert!(matches_app_pattern("Cyberpunk2077.exe", "cyberpunk"));
        assert!(!matches_app_pattern("explorer.exe", "photoshop"));
    }
}
