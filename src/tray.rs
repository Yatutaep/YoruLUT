use crate::config::Config;
use crate::d2d::to_wide;
use crate::i18n::{strings, Lang};
use crate::lut::{LutPresetInfo, PresetKind};
use std::mem::{size_of, zeroed};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, WM_APP, WM_COMMAND,
};
use windows::core::PCWSTR;

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 10;

pub mod tray_cmd {
    pub const TOGGLE_ENABLED: u32 = 2001;
    pub const TOGGLE_HUD: u32 = 2002;
    pub const TOGGLE_SPLIT: u32 = 2003;
    pub const TAKE_SHOT: u32 = 2004;
    pub const TAKE_SPLIT_SHOT: u32 = 2005;
    pub const ENGINE_SHADER: u32 = 2010;
    pub const ENGINE_MATRIX: u32 = 2011;
    pub const QUALITY_LOW: u32 = 2012;
    pub const QUALITY_MED: u32 = 2013;
    pub const QUALITY_ULTRA: u32 = 2014;
    pub const LANG_RU: u32 = 2015;
    pub const LANG_EN: u32 = 2016;
    pub const OPEN_LUTS: u32 = 2020;
    pub const RELOAD_LUTS: u32 = 2021;
    pub const OPEN_CONFIG: u32 = 2022;
    pub const TOGGLE_AUTOSTART: u32 = 2023;
    pub const TOGGLE_ALL_MONITORS: u32 = 2024;
    pub const EXIT: u32 = 2099;
    pub const PRESET_BASE: u32 = 2100;
}

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_cyber_prism_icon().unwrap_or_default();
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = icon;
        let tip = to_wide("YoruLUT — Cyberpunk Desktop LUT");
        let n = tip.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&tip[..n]);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self {
            hwnd,
            id: 1,
            icon,
            added,
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let mut nid: NOTIFYICONDATAW = zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = self.id;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

fn create_cyber_prism_icon() -> Option<HICON> {
    const SZ: i32 = 32;
    unsafe {
        let screen_dc = GetDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SZ,
                biHeight: -SZ,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..zeroed()
            },
            ..zeroed()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP = CreateDIBSection(
            Some(screen_dc),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )
        .ok()?;
        ReleaseDC(None, screen_dc);
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            return None;
        }

        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (SZ * SZ) as usize);
        let cx = 15.5_f32;
        let cy = 15.5_f32;
        for y in 0..SZ {
            for x in 0..SZ {
                let dx = (x as f32 - cx).abs();
                let dy = (y as f32 - cy).abs();
                let manhattan = dx + dy;
                let mut a = 0.0_f32;
                let mut r = 14.0_f32;
                let mut g = 18.0_f32;
                let mut b = 34.0_f32;

                if manhattan <= 14.5 {
                    let edge = (14.5 - manhattan).clamp(0.0, 1.2) / 1.2;
                    a = 248.0 * edge;
                    let t = ((x as f32) / (SZ as f32)).clamp(0.0, 1.0);
                    if manhattan >= 10.2 || (dx < 5.0 && dy < 5.0 && manhattan >= 2.8) {
                        r = 0.0 + 255.0 * t;
                        g = 240.0 + (42.0 - 240.0) * t;
                        b = 255.0 + (133.0 - 255.0) * t;
                    }
                }
                let a8 = a.round().clamp(0.0, 255.0) as u32;
                let r8 = (r * a / 255.0).round().clamp(0.0, 255.0) as u32;
                let g8 = (g * a / 255.0).round().clamp(0.0, 255.0) as u32;
                let b8 = (b * a / 255.0).round().clamp(0.0, 255.0) as u32;
                px[(y * SZ + x) as usize] = (a8 << 24) | (r8 << 16) | (g8 << 8) | b8;
            }
        }

        let mask_bmp = CreateBitmap(SZ, SZ, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
        icon
    }
}

fn add_item(menu: HMENU, id: u32, label: &str, checked: Option<bool>) {
    let w = to_wide(label);
    let mut flags = MF_STRING;
    if let Some(c) = checked {
        flags |= if c { MF_CHECKED } else { MF_UNCHECKED };
    }
    unsafe {
        let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr()));
    }
}

pub fn show_tray_menu(
    hwnd: HWND,
    cfg: &Config,
    presets: &[LutPresetInfo],
    hud_visible: bool,
    autostart: bool,
) {
    let lang = Lang::from_str(&cfg.language);
    let s = strings(lang);

    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        add_item(menu, tray_cmd::TOGGLE_ENABLED, s.tray_enable, Some(cfg.enabled));
        add_item(menu, tray_cmd::TOGGLE_HUD, s.tray_hud, Some(hud_visible));
        add_item(menu, tray_cmd::TOGGLE_SPLIT, s.tray_split, Some(cfg.split_preview));
        add_item(menu, tray_cmd::TAKE_SHOT, s.tray_shot, None);
        add_item(menu, tray_cmd::TAKE_SPLIT_SHOT, s.tray_shot_split, None);
        add_item(
            menu,
            tray_cmd::TOGGLE_ALL_MONITORS,
            s.tray_all_monitors,
            Some(cfg.all_monitors),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(preset_sub) = CreatePopupMenu() {
            for (idx, p) in presets.iter().take(24).enumerate() {
                let label = if p.kind == PresetKind::Custom {
                    format!("★ {}", p.display_name)
                } else {
                    p.display_name.clone()
                };
                add_item(
                    preset_sub,
                    tray_cmd::PRESET_BASE + idx as u32,
                    &label,
                    Some(cfg.preset == p.id),
                );
            }
            let lbl = to_wide(s.tray_presets);
            let _ = AppendMenuW(menu, MF_POPUP, preset_sub.0 as usize, PCWSTR(lbl.as_ptr()));
        }

        if let Ok(qual_sub) = CreatePopupMenu() {
            add_item(qual_sub, tray_cmd::QUALITY_LOW, s.q_low, Some(cfg.quality_preset == "low"));
            add_item(
                qual_sub,
                tray_cmd::QUALITY_MED,
                s.q_med,
                Some(cfg.quality_preset == "medium"),
            );
            add_item(
                qual_sub,
                tray_cmd::QUALITY_ULTRA,
                s.q_ultra,
                Some(cfg.quality_preset == "ultra"),
            );
            let lbl = to_wide(s.tray_quality);
            let _ = AppendMenuW(menu, MF_POPUP, qual_sub.0 as usize, PCWSTR(lbl.as_ptr()));
        }

        if let Ok(eng_sub) = CreatePopupMenu() {
            add_item(
                eng_sub,
                tray_cmd::ENGINE_SHADER,
                s.tray_eng_shader,
                Some(cfg.engine == "shader"),
            );
            add_item(
                eng_sub,
                tray_cmd::ENGINE_MATRIX,
                s.tray_eng_matrix,
                Some(cfg.engine == "matrix"),
            );
            let lbl = to_wide(s.tray_engine);
            let _ = AppendMenuW(menu, MF_POPUP, eng_sub.0 as usize, PCWSTR(lbl.as_ptr()));
        }

        if let Ok(lang_sub) = CreatePopupMenu() {
            add_item(lang_sub, tray_cmd::LANG_RU, "Русский (RU)", Some(lang == Lang::Ru));
            add_item(lang_sub, tray_cmd::LANG_EN, "English (EN)", Some(lang == Lang::En));
            let lbl = to_wide(s.tray_lang);
            let _ = AppendMenuW(menu, MF_POPUP, lang_sub.0 as usize, PCWSTR(lbl.as_ptr()));
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add_item(menu, tray_cmd::OPEN_LUTS, s.tray_open_luts, None);
        add_item(menu, tray_cmd::RELOAD_LUTS, s.tray_reload, None);
        add_item(menu, tray_cmd::OPEN_CONFIG, s.tray_open_cfg, None);
        add_item(menu, tray_cmd::TOGGLE_AUTOSTART, s.tray_autostart, Some(autostart));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add_item(menu, tray_cmd::EXIT, s.tray_exit, None);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);

        if cmd.0 != 0 {
            let _ = PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(cmd.0 as usize), LPARAM(0));
        }
    }
}
