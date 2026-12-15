#![cfg_attr(not(test), windows_subsystem = "windows")]

mod automation;
mod config;
mod d2d;
mod hud;
mod i18n;
mod lut;
mod matrix_engine;
mod png;
mod prompt;
mod shader_engine;
mod tray;

use crate::automation::{
    is_on_battery, local_timestamp, probe_foreground_window, schedule_preset_for_slot,
    time_slot_for_hour, TimeSlot,
};
use crate::config::Config;
use crate::d2d::{to_wide, D2dContext};
use crate::hud::{
    decode_cmd, AutoHudView, HudCommand, HudTab, HudWindow, SliderId, WM_HUD_COMMAND,
    WM_HUD_REDRAW, WM_HUD_SLIDER,
};
use crate::i18n::{strings, Lang};
use crate::lut::{
    ensure_builtin_cube_files, export_custom_cube_to_dir, list_available_presets, list_base_luts,
    luts_directory, resolve_lut, Lut3D, LutPresetInfo,
};
use crate::matrix_engine::MatrixEngine;
use crate::prompt::prompt_preset_name;
use crate::shader_engine::{ShaderController, WM_OVERLAY_SHOWN, WM_SCREENSHOT_SAVED};
use crate::tray::{show_tray_menu, tray_cmd, TrayIcon, WM_TRAY_CALLBACK};
use std::cell::RefCell;
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{
    FreeLibrary, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
    HWND_MESSAGE, MSG, SW_SHOWNORMAL, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};
use windows::core::{PCSTR, PCWSTR};

const COORD_CLASS: &str = "YoruLutCoordinatorWindow";
const TIMER_WATCH: usize = 1;
const HK_TOGGLE: i32 = 1;
const HK_HUD: i32 = 2;
const HK_SPLIT: i32 = 3;
const HK_NEXT: i32 = 4;
const HK_QUIT: i32 = 5;
const HK_SHOT: i32 = 6;

struct AppState {
    coord_hwnd: HWND,
    cfg: Config,
    cfg_path: PathBuf,
    luts_dir: PathBuf,
    screenshots_dir: PathBuf,
    presets: Vec<LutPresetInfo>,
    base_luts: Vec<LutPresetInfo>,
    active_lut: Lut3D,
    shader: ShaderController,
    matrix: MatrixEngine,
    d2d: D2dContext,
    hud: HudWindow,
    _tray: TrayIcon,
    dirty_save: bool,
    fallback_checked: bool,
    notice_ticks: u8,
    fg_exe: Option<String>,
    on_battery: bool,
    bypass_reason: Option<String>,
    time_slot: TimeSlot,
    last_schedule_slot: Option<TimeSlot>,
    last_app_rule_preset: Option<String>,
    pre_app_preset: Option<String>,
    last_monitor_count: usize,
}

impl AppState {
    fn effective_config(&self) -> Config {
        let mut eff = self.cfg.clone();
        if self.bypass_reason.is_some() {
            eff.enabled = false;
        }
        if self.cfg.battery_saver && self.on_battery && (eff.fps_cap == 0 || eff.fps_cap > 30) {
            eff.fps_cap = 30;
        }
        eff
    }

    fn sync_engines(&mut self) {
        let eff = self.effective_config();
        self.shader.update_config(&eff);
        self.matrix.apply(&eff, &self.active_lut);
    }

    fn ensure_shader_started(&mut self) {
        self.fallback_checked = false;
        if !self.shader.is_alive() {
            let eff = self.effective_config();
            self.shader = ShaderController::start(
                self.coord_hwnd,
                eff,
                self.active_lut.clone(),
            );
        }
    }

    fn base_lut_label(&self) -> String {
        if self.cfg.grade.base_lut == "none" {
            let s = strings(Lang::from_str(&self.cfg.language));
            return s.base_lut_none.to_string();
        }
        self.base_luts
            .iter()
            .find(|b| b.id == self.cfg.grade.base_lut)
            .map(|b| b.display_name.clone())
            .unwrap_or_else(|| self.cfg.grade.base_lut.clone())
    }

    fn render_hud(&mut self) {
        let base_lbl = self.base_lut_label();
        let auto = is_autostart_enabled();
        let fg_excl = self
            .fg_exe
            .as_deref()
            .map(|e| self.cfg.is_app_excluded(e))
            .unwrap_or(false);
        let auto_view = AutoHudView {
            fg_exe: self.fg_exe.as_deref(),
            fg_excluded: fg_excl,
            on_battery: self.on_battery,
            time_slot: self.time_slot,
            monitor_count: self.shader.active_monitor_count(),
            bypass_reason: self.bypass_reason.as_deref(),
        };
        self.hud.render(
            &self.d2d,
            &self.cfg,
            &self.presets,
            &base_lbl,
            auto,
            &auto_view,
        );
    }

    fn set_notice(&mut self, msg: impl Into<String>) {
        self.hud.status_notice = Some(msg.into());
        self.notice_ticks = 6;
    }

    fn apply_preset_runtime(&mut self, id: &str) {
        self.cfg.apply_preset(id);
        self.active_lut = resolve_lut(&self.cfg.grade.base_lut, &self.luts_dir);
        self.shader.set_lut(self.active_lut.clone());
        self.sync_engines();
    }

    fn select_preset_by_id(&mut self, id: &str) {
        self.last_app_rule_preset = None;
        self.pre_app_preset = None;
        self.apply_preset_runtime(id);
        self.dirty_save = true;
        self.render_hud();
    }

    fn cycle_schedule_preset(&mut self, slot: TimeSlot) {
        if self.presets.is_empty() {
            return;
        }
        let cur_id = match slot {
            TimeSlot::Day => &self.cfg.day_preset,
            TimeSlot::Evening => &self.cfg.evening_preset,
            TimeSlot::Night => &self.cfg.night_preset,
        };
        let cur_idx = self
            .presets
            .iter()
            .position(|p| p.id == *cur_id)
            .unwrap_or(0);
        let next_id = self.presets[(cur_idx + 1) % self.presets.len()].id.clone();
        match slot {
            TimeSlot::Day => self.cfg.day_preset = next_id.clone(),
            TimeSlot::Evening => self.cfg.evening_preset = next_id.clone(),
            TimeSlot::Night => self.cfg.night_preset = next_id.clone(),
        }
        if self.cfg.schedule_enabled && self.time_slot == slot {
            self.apply_preset_runtime(&next_id);
        }
        self.dirty_save = true;
        self.render_hud();
    }

    fn take_screenshot(&mut self, split_override: Option<bool>) {
        if !self.shader.is_alive() {
            let s = strings(Lang::from_str(&self.cfg.language));
            self.set_notice(s.notice_shot_err);
            self.render_hud();
            return;
        }
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let ts = local_timestamp();
        let suffix = if split_override == Some(true) {
            "_split"
        } else {
            ""
        };
        let fname = format!(
            "yorulut_{:04}{:02}{:02}_{:02}{:02}{:02}{}.png",
            ts.year, ts.month, ts.day, ts.hour, ts.minute, ts.second, suffix
        );
        let out_path = self.screenshots_dir.join(fname);
        self.shader.request_screenshot(split_override, pt, out_path);
    }

    fn evaluate_automation(&mut self) {
        let mut changed_hud = false;
        let mut need_sync = false;

        let new_bat = is_on_battery();
        if new_bat != self.on_battery {
            self.on_battery = new_bat;
            changed_hud = true;
            if self.cfg.battery_saver {
                need_sync = true;
            }
        }

        let mon_cnt = self.shader.active_monitor_count();
        if mon_cnt != self.last_monitor_count {
            self.last_monitor_count = mon_cnt;
            changed_hud = true;
        }

        let ts = local_timestamp();
        let slot = time_slot_for_hour(
            ts.hour,
            self.cfg.day_start_hour,
            self.cfg.evening_start_hour,
            self.cfg.night_start_hour,
        );
        if slot != self.time_slot {
            self.time_slot = slot;
            changed_hud = true;
        }

        let probe = probe_foreground_window();
        if !probe.is_own_process {
            if let Some(ref exe) = probe.exe_name {
                let lower = exe.to_ascii_lowercase();
                if !matches!(
                    lower.as_str(),
                    "explorer.exe"
                        | "shellexperiencehost.exe"
                        | "searchhost.exe"
                        | "startmenuexperiencehost.exe"
                ) && self.fg_exe.as_deref() != Some(exe.as_str())
                {
                    self.fg_exe = Some(exe.clone());
                    changed_hud = true;
                }
            }

            let new_bypass = if self.cfg.pause_on_fullscreen && probe.is_fullscreen {
                Some(
                    probe
                        .exe_name
                        .clone()
                        .unwrap_or_else(|| "Fullscreen".to_string()),
                )
            } else if self.cfg.app_rules_enabled {
                if let Some(ref exe) = probe.exe_name {
                    if self.cfg.is_app_excluded(exe) {
                        Some(exe.clone())
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            if new_bypass != self.bypass_reason {
                self.bypass_reason = new_bypass;
                need_sync = true;
                changed_hud = true;
            }

            if self.cfg.app_rules_enabled {
                let matched_rule = probe
                    .exe_name
                    .as_deref()
                    .and_then(|exe| self.cfg.find_app_preset(exe).map(|s| s.to_string()));
                if let Some(rule_preset) = matched_rule {
                    if self.last_app_rule_preset.as_deref() != Some(rule_preset.as_str()) {
                        if self.pre_app_preset.is_none() {
                            self.pre_app_preset = Some(self.cfg.preset.clone());
                        }
                        self.last_app_rule_preset = Some(rule_preset.clone());
                        if self.cfg.preset != rule_preset {
                            self.apply_preset_runtime(&rule_preset);
                            changed_hud = true;
                        }
                    }
                } else if self.last_app_rule_preset.is_some() {
                    self.last_app_rule_preset = None;
                    if let Some(prev) = self.pre_app_preset.take() {
                        if self.cfg.preset != prev {
                            self.apply_preset_runtime(&prev);
                            changed_hud = true;
                        }
                    }
                }
            } else if self.last_app_rule_preset.is_some() {
                self.last_app_rule_preset = None;
                self.pre_app_preset = None;
            }
        }

        if self.cfg.schedule_enabled {
            if self.last_schedule_slot != Some(slot) {
                self.last_schedule_slot = Some(slot);
                let target = schedule_preset_for_slot(&self.cfg, slot).to_string();
                if self.last_app_rule_preset.is_none() && self.cfg.preset != target {
                    self.apply_preset_runtime(&target);
                    changed_hud = true;
                }
            }
        } else {
            self.last_schedule_slot = None;
        }

        if need_sync {
            self.sync_engines();
        }
        if changed_hud && self.hud.visible {
            self.render_hud();
        }
    }

    fn reload_luts(&mut self) {
        ensure_builtin_cube_files(&self.luts_dir);
        self.presets = list_available_presets(&self.luts_dir, &self.cfg);
        self.base_luts = list_base_luts(&self.luts_dir);
        self.active_lut = resolve_lut(&self.cfg.grade.base_lut, &self.luts_dir);
        self.shader.set_lut(self.active_lut.clone());
        self.sync_engines();
        let msg = strings(Lang::from_str(&self.cfg.language)).notice_reloaded;
        self.set_notice(msg);
        self.render_hud();
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn enable_dark_win32_menus() {
    type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemesFn = unsafe extern "system" fn();
    unsafe {
        let dll_w = to_wide("uxtheme.dll");
        if let Ok(hmod) = LoadLibraryW(PCWSTR(dll_w.as_ptr())) {
            if let Some(p_mode) = GetProcAddress(hmod, PCSTR(135usize as *const u8)) {
                let set_mode: SetPreferredAppModeFn = std::mem::transmute(p_mode);
                let _ = set_mode(1); // AllowDark
            }
            if let Some(p_flush) = GetProcAddress(hmod, PCSTR(136usize as *const u8)) {
                let flush: FlushMenuThemesFn = std::mem::transmute(p_flush);
                flush();
            }
            let _ = FreeLibrary(hmod);
        }
    }
}

fn attach_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn handle_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return None;
    }

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--version" | "-V" => {
                attach_console();
                println!("YoruLUT v{}", env!("CARGO_PKG_VERSION"));
                return Some(0);
            }
            "--help" | "-h" => {
                attach_console();
                println!("YoruLUT — System-wide Cyberpunk 3D LUT & Shader Grade");
                println!("Usage: yorulut.exe [OPTIONS]");
                println!("  --check            Validate config & export built-in .cube LUTs");
                println!("  --export-luts      Export built-in presets to luts/*.cube");
                println!("  --preset <id>      Set active preset in config.toml");
                println!("  --quit             Stop a running YoruLUT instance");
                println!("  --version          Show version");
                return Some(0);
            }
            "--check" => {
                attach_console();
                let luts_dir = luts_directory();
                ensure_builtin_cube_files(&luts_dir);
                let (cfg, path) = Config::load_or_create();
                let presets = list_available_presets(&luts_dir, &cfg);
                let lut = resolve_lut(&cfg.grade.base_lut, &luts_dir);
                println!(
                    "Config OK: {} (lang={}, engine={}, quality={}, preset={}, lut={}, lut_size={}, presets={})",
                    path.display(),
                    cfg.language,
                    cfg.engine,
                    cfg.quality_preset,
                    cfg.preset,
                    lut.name,
                    lut.size,
                    presets.len()
                );
                return Some(0);
            }
            "--export-luts" => {
                attach_console();
                let luts_dir = luts_directory();
                ensure_builtin_cube_files(&luts_dir);
                println!("Exported built-in .cube LUTs to {}", luts_dir.display());
                return Some(0);
            }
            "--preset" => {
                attach_console();
                if let Some(id) = args.get(i + 1) {
                    let (mut cfg, path) = Config::load_or_create();
                    cfg.apply_preset(id);
                    if let Err(e) = Config::save_to(&cfg, &path) {
                        eprintln!("Failed to save config: {e}");
                        return Some(1);
                    }
                    println!("Applied preset '{}' to {}", cfg.preset, path.display());
                    return Some(0);
                } else {
                    eprintln!("--preset requires a preset id");
                    return Some(1);
                }
            }
            "--quit" => {
                let cw = to_wide(COORD_CLASS);
                unsafe {
                    if let Ok(hwnd) = FindWindowW(PCWSTR(cw.as_ptr()), PCWSTR::null()) {
                        if !hwnd.0.is_null() {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                return Some(0);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn main() {
    if let Some(code) = handle_cli() {
        std::process::exit(code);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        enable_dark_win32_menus();

        let mutex_w = to_wide("Local\\YoruLutInstanceMutex");
        let _mutex = CreateMutexW(None, false, PCWSTR(mutex_w.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CoUninitialize();
            return;
        }

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_w = to_wide(COORD_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(coord_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..zeroed()
        };
        let _ = RegisterClassW(&wc);

        let Ok(coord_hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinst.into()),
            None,
        ) else {
            CoUninitialize();
            return;
        };

        let luts_dir = luts_directory();
        let screenshots_dir = if let Some(p) = luts_dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            p.join("screenshots")
        } else {
            PathBuf::from("screenshots")
        };
        ensure_builtin_cube_files(&luts_dir);
        let (cfg, cfg_path) = Config::load_or_create();
        let presets = list_available_presets(&luts_dir, &cfg);
        let base_luts = list_base_luts(&luts_dir);
        let active_lut = resolve_lut(&cfg.grade.base_lut, &luts_dir);

        let initial_ts = local_timestamp();
        let initial_slot = time_slot_for_hour(
            initial_ts.hour,
            cfg.day_start_hour,
            cfg.evening_start_hour,
            cfg.night_start_hour,
        );
        let initial_bat = is_on_battery();

        let shader = ShaderController::start(coord_hwnd, cfg.clone(), active_lut.clone());
        let mut matrix = MatrixEngine::new();
        matrix.apply(&cfg, &active_lut);

        let Ok(d2d) = D2dContext::new() else {
            CoUninitialize();
            return;
        };
        let Some(hud) = HudWindow::new(coord_hwnd) else {
            CoUninitialize();
            return;
        };
        let tray = TrayIcon::new(coord_hwnd);

        let mut app = AppState {
            coord_hwnd,
            cfg,
            cfg_path,
            luts_dir,
            screenshots_dir,
            presets,
            base_luts,
            active_lut,
            shader,
            matrix,
            d2d,
            hud,
            _tray: tray,
            dirty_save: false,
            fallback_checked: false,
            notice_ticks: 0,
            fg_exe: None,
            on_battery: initial_bat,
            bypass_reason: None,
            time_slot: initial_slot,
            last_schedule_slot: None,
            last_app_rule_preset: None,
            pre_app_preset: None,
            last_monitor_count: 1,
        };
        app.evaluate_automation();
        if app.cfg.show_hud_on_start {
            app.hud.set_visible(true);
            app.render_hud();
        }

        APP_STATE.with(|slot| {
            *slot.borrow_mut() = Some(app);
        });

        let _ = SetTimer(Some(coord_hwnd), TIMER_WATCH, 500, None);
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_TOGGLE,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'C' as u32,
        );
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_HUD,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'X' as u32,
        );
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_SPLIT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'S' as u32,
        );
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_NEXT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'N' as u32,
        );
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_QUIT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'Q' as u32,
        );
        let _ = RegisterHotKey(
            Some(coord_hwnd),
            HK_SHOT,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'P' as u32,
        );

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        APP_STATE.with(|slot| {
            *slot.borrow_mut() = None;
        });
        CoUninitialize();
    }
}

unsafe extern "system" fn coord_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == TIMER_WATCH {
                APP_STATE.with(|slot| {
                    if let Some(app) = slot.borrow_mut().as_mut() {
                        app.evaluate_automation();
                        if !app.fallback_checked && app.cfg.engine == "shader" {
                            if app.shader.needs_matrix_fallback().is_some() {
                                app.fallback_checked = true;
                                app.cfg.engine = "matrix".to_string();
                                app.sync_engines();
                                app.render_hud();
                            }
                        }
                        if app.notice_ticks > 0 {
                            app.notice_ticks -= 1;
                            if app.notice_ticks == 0 {
                                app.hud.status_notice = None;
                                app.render_hud();
                            }
                        }
                        if app.dirty_save {
                            app.dirty_save = false;
                            let _ = Config::save_to(&app.cfg, &app.cfg_path);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam.0 as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP {
                APP_STATE.with(|slot| {
                    if let Some(app) = slot.borrow_mut().as_mut() {
                        let next = !app.hud.visible;
                        app.hud.set_visible(next);
                        if next {
                            app.render_hud();
                        }
                    }
                });
            } else if ev == WM_RBUTTONUP {
                APP_STATE.with(|slot| {
                    if let Some(app) = slot.borrow().as_ref() {
                        show_tray_menu(
                            hwnd,
                            &app.cfg,
                            &app.presets,
                            app.hud.visible,
                            is_autostart_enabled(),
                        );
                    }
                });
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow_mut().as_mut() {
                    match wparam.0 as i32 {
                        HK_TOGGLE => {
                            app.cfg.enabled = !app.cfg.enabled;
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        HK_HUD => {
                            let next = !app.hud.visible;
                            app.hud.set_visible(next);
                            if next {
                                app.render_hud();
                            }
                        }
                        HK_SPLIT => {
                            app.cfg.split_preview = !app.cfg.split_preview;
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        HK_NEXT => {
                            if !app.presets.is_empty() {
                                let cur_idx = app
                                    .presets
                                    .iter()
                                    .position(|p| p.id == app.cfg.preset)
                                    .unwrap_or(0);
                                let next_id =
                                    app.presets[(cur_idx + 1) % app.presets.len()].id.clone();
                                app.select_preset_by_id(&next_id);
                            }
                        }
                        HK_QUIT => unsafe {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        },
                        HK_SHOT => app.take_screenshot(None),
                        _ => {}
                    }
                }
            });
            LRESULT(0)
        }
        WM_SCREENSHOT_SAVED => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow_mut().as_mut() {
                    if let Some(res) = app.shader.take_screenshot_result() {
                        let s = strings(Lang::from_str(&app.cfg.language));
                        match res {
                            Ok(fname) => app.set_notice(format!("{}: {fname}", s.notice_shot)),
                            Err(_) => app.set_notice(s.notice_shot_err),
                        }
                        app.render_hud();
                    }
                }
            });
            LRESULT(0)
        }
        WM_OVERLAY_SHOWN => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow().as_ref() {
                    app.hud.ensure_above_overlay();
                }
            });
            LRESULT(0)
        }
        WM_HUD_REDRAW => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow_mut().as_mut() {
                    app.render_hud();
                }
            });
            LRESULT(0)
        }
        WM_HUD_SLIDER => {
            if let Some(sid) = SliderId::from_usize(wparam.0) {
                let t = ((lparam.0 as f32) / 1000.0).clamp(0.0, 1.0);
                APP_STATE.with(|slot| {
                    if let Some(app) = slot.borrow_mut().as_mut() {
                        match sid {
                            SliderId::LutIntensity => app.cfg.grade.lut_intensity = t,
                            SliderId::Bloom => app.cfg.grade.bloom = t,
                            SliderId::Chromatic => app.cfg.grade.chromatic_aberration = t,
                            SliderId::Scanlines => app.cfg.grade.scanlines = t,
                            SliderId::Grain => app.cfg.grade.grain = t,
                            SliderId::Vignette => app.cfg.grade.vignette = t,
                            SliderId::Contrast => app.cfg.grade.contrast = 0.7 + t * 0.8,
                            SliderId::Vibrance => app.cfg.grade.vibrance = -0.5 + t * 1.3,
                            SliderId::ShadowHue => app.cfg.grade.shadow_hue = t,
                            SliderId::ShadowAmt => app.cfg.grade.shadow_amt = t,
                            SliderId::HighHue => app.cfg.grade.high_hue = t,
                            SliderId::HighAmt => app.cfg.grade.high_amt = t,
                            SliderId::Temperature => app.cfg.grade.temperature = t * 2.0 - 1.0,
                            SliderId::Tint => app.cfg.grade.tint = t * 2.0 - 1.0,
                            SliderId::HueShift => app.cfg.grade.hue_shift = t - 0.5,
                            SliderId::BlackLift => app.cfg.grade.black_lift = t * 0.25,
                            SliderId::Exposure => app.cfg.grade.exposure = t - 0.5,
                            SliderId::Gamma => app.cfg.grade.gamma = 0.75 + t * 0.60,
                            SliderId::Sharpness => {
                                app.cfg.grade.sharpness = t;
                                app.cfg.quality_preset = "custom".to_string();
                            }
                            SliderId::BloomThreshold => app.cfg.grade.bloom_threshold = 0.25 + t * 0.70,
                            SliderId::Dither => {
                                app.cfg.grade.dither = t;
                                app.cfg.quality_preset = "custom".to_string();
                            }
                            SliderId::SplitPos => app.cfg.split_pos = 0.05 + t * 0.90,
                        }
                        app.sync_engines();
                        app.dirty_save = true;
                        app.render_hud();
                    }
                });
            }
            LRESULT(0)
        }
        WM_HUD_COMMAND => {
            if let Some(cmd) = decode_cmd(wparam.0) {
                match cmd {
                    HudCommand::NewCustomPreset => {
                        let info = APP_STATE.with(|slot| {
                            slot.borrow().as_ref().map(|app| {
                                (
                                    app.hud.hwnd,
                                    app.cfg.next_suggested_custom_name(),
                                    Lang::from_str(&app.cfg.language),
                                )
                            })
                        });
                        if let Some((owner, suggested, lang)) = info {
                            let s = strings(lang);
                            if let Some(name) = prompt_preset_name(
                                owner,
                                s.dlg_new_title,
                                s.dlg_new_label,
                                &suggested,
                                s.dlg_ok,
                                s.dlg_cancel,
                            ) {
                                APP_STATE.with(|slot| {
                                    if let Some(app) = slot.borrow_mut().as_mut() {
                                        let created = app.cfg.create_custom_preset(&name);
                                        app.presets =
                                            list_available_presets(&app.luts_dir, &app.cfg);
                                        let msg = format!("{}: {}", s.notice_saved, created.name);
                                        app.set_notice(msg);
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                });
                            }
                        }
                    }
                    HudCommand::RenameCustomPreset => {
                        let info = APP_STATE.with(|slot| {
                            slot.borrow().as_ref().and_then(|app| {
                                app.cfg.active_custom_name().map(|n| {
                                    (app.hud.hwnd, n.to_string(), Lang::from_str(&app.cfg.language))
                                })
                            })
                        });
                        if let Some((owner, current, lang)) = info {
                            let s = strings(lang);
                            if let Some(new_name) = prompt_preset_name(
                                owner,
                                s.dlg_rename_title,
                                s.dlg_rename_label,
                                &current,
                                s.dlg_ok,
                                s.dlg_cancel,
                            ) {
                                APP_STATE.with(|slot| {
                                    if let Some(app) = slot.borrow_mut().as_mut() {
                                        if app.cfg.rename_active_custom_preset(&new_name) {
                                            app.presets =
                                                list_available_presets(&app.luts_dir, &app.cfg);
                                            app.set_notice(format!("{}: {}", s.notice_renamed, new_name));
                                            app.dirty_save = true;
                                            app.render_hud();
                                        }
                                    }
                                });
                            }
                        }
                    }
                    HudCommand::ExportCube => {
                        let info = APP_STATE.with(|slot| {
                            slot.borrow().as_ref().map(|app| {
                                let suggested = app
                                    .cfg
                                    .active_custom_name()
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| app.cfg.next_suggested_custom_name());
                                (app.hud.hwnd, suggested, Lang::from_str(&app.cfg.language))
                            })
                        });
                        if let Some((owner, suggested, lang)) = info {
                            let s = strings(lang);
                            if let Some(name) = prompt_preset_name(
                                owner,
                                s.dlg_export_title,
                                s.dlg_export_label,
                                &suggested,
                                s.dlg_ok,
                                s.dlg_cancel,
                            ) {
                                APP_STATE.with(|slot| {
                                    if let Some(app) = slot.borrow_mut().as_mut() {
                                        if let Ok(path) = export_custom_cube_to_dir(
                                            &name,
                                            &app.active_lut,
                                            &app.cfg.grade,
                                            &app.luts_dir,
                                        ) {
                                            let fname = path
                                                .file_name()
                                                .and_then(|x| x.to_str())
                                                .unwrap_or("custom.cube")
                                                .to_string();
                                            app.presets =
                                                list_available_presets(&app.luts_dir, &app.cfg);
                                            app.base_luts = list_base_luts(&app.luts_dir);
                                            app.set_notice(format!("{}: {fname}", s.notice_exported));
                                            app.render_hud();
                                        }
                                    }
                                });
                            }
                        }
                    }
                    other => {
                        APP_STATE.with(|slot| {
                            if let Some(app) = slot.borrow_mut().as_mut() {
                                let s = strings(Lang::from_str(&app.cfg.language));
                                match other {
                                    HudCommand::ToggleEnabled => {
                                        app.cfg.enabled = !app.cfg.enabled;
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleEngine => {
                                        app.cfg.engine = if app.cfg.engine == "matrix" {
                                            "shader".to_string()
                                        } else {
                                            "matrix".to_string()
                                        };
                                        if app.cfg.engine == "shader" {
                                            app.ensure_shader_started();
                                        }
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleLang => {
                                        app.cfg.language = if app.cfg.language == "en" {
                                            "ru".to_string()
                                        } else {
                                            "en".to_string()
                                        };
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleSplit => {
                                        app.cfg.split_preview = !app.cfg.split_preview;
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::OpenLutsFolder => open_in_shell(&app.luts_dir),
                                    HudCommand::ReloadLuts => app.reload_luts(),
                                    HudCommand::ResetPreset => {
                                        let id = app.cfg.preset.clone();
                                        app.select_preset_by_id(&id);
                                        app.set_notice(s.notice_reset);
                                        app.render_hud();
                                    }
                                    HudCommand::HideHud => app.hud.set_visible(false),
                                    HudCommand::TabFx => {
                                        app.hud.active_tab = HudTab::FxAndLut;
                                        app.render_hud();
                                    }
                                    HudCommand::TabColor => {
                                        app.hud.active_tab = HudTab::ColorLab;
                                        app.render_hud();
                                    }
                                    HudCommand::TabQuality => {
                                        app.hud.active_tab = HudTab::Quality;
                                        app.render_hud();
                                    }
                                    HudCommand::TabAuto => {
                                        app.hud.active_tab = HudTab::Auto;
                                        app.render_hud();
                                    }
                                    HudCommand::SaveCustomPreset => {
                                        if app.cfg.update_active_custom_preset() {
                                            app.set_notice(s.notice_updated);
                                            app.dirty_save = true;
                                            app.render_hud();
                                        }
                                    }
                                    HudCommand::DeleteCustomPreset => {
                                        if app.cfg.delete_active_custom_preset() {
                                            app.presets =
                                                list_available_presets(&app.luts_dir, &app.cfg);
                                            app.active_lut = resolve_lut(
                                                &app.cfg.grade.base_lut,
                                                &app.luts_dir,
                                            );
                                            app.shader.set_lut(app.active_lut.clone());
                                            app.sync_engines();
                                            app.set_notice(s.notice_deleted);
                                            app.dirty_save = true;
                                            app.render_hud();
                                        }
                                    }
                                    HudCommand::CycleBaseLut => {
                                        if !app.base_luts.is_empty() {
                                            let cur = app
                                                .base_luts
                                                .iter()
                                                .position(|b| b.id == app.cfg.grade.base_lut)
                                                .unwrap_or(0);
                                            let next = app.base_luts[(cur + 1) % app.base_luts.len()]
                                                .id
                                                .clone();
                                            app.cfg.grade.base_lut = next.clone();
                                            if next == "none" {
                                                app.cfg.grade.lut_intensity = 0.0;
                                            } else if app.cfg.grade.lut_intensity < 0.05 {
                                                app.cfg.grade.lut_intensity = 0.78;
                                            }
                                            app.active_lut = resolve_lut(&next, &app.luts_dir);
                                            app.shader.set_lut(app.active_lut.clone());
                                            app.sync_engines();
                                            app.dirty_save = true;
                                            app.render_hud();
                                        }
                                    }
                                    HudCommand::QualityLow => {
                                        app.cfg.apply_quality_profile("low");
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::QualityMedium => {
                                        app.cfg.apply_quality_profile("medium");
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::QualityUltra => {
                                        app.cfg.apply_quality_profile("ultra");
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::CycleFpsCap => {
                                        app.cfg.fps_cap = match app.cfg.fps_cap {
                                            30 => 60,
                                            60 => 120,
                                            120 => 144,
                                            144 => 0,
                                            _ => 30,
                                        };
                                        app.cfg.quality_preset = "custom".to_string();
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::CycleBloomQuality => {
                                        app.cfg.bloom_quality = (app.cfg.bloom_quality + 1) % 3;
                                        app.cfg.quality_preset = "custom".to_string();
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleProtectCenter => {
                                        app.cfg.protect_center_text = !app.cfg.protect_center_text;
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleShowHudStart => {
                                        app.cfg.show_hud_on_start = !app.cfg.show_hud_on_start;
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleAutostart => {
                                        let _ = set_autostart(!is_autostart_enabled());
                                        app.render_hud();
                                    }
                                    HudCommand::TakeScreenshot => app.take_screenshot(None),
                                    HudCommand::TakeSplitScreenshot => app.take_screenshot(Some(true)),
                                    HudCommand::OpenScreenshotsFolder => {
                                        let _ = std::fs::create_dir_all(&app.screenshots_dir);
                                        open_in_shell(&app.screenshots_dir);
                                    }
                                    HudCommand::ToggleAllMonitors => {
                                        app.cfg.all_monitors = !app.cfg.all_monitors;
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::TogglePauseFullscreen => {
                                        app.cfg.pause_on_fullscreen = !app.cfg.pause_on_fullscreen;
                                        app.evaluate_automation();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleAppRules => {
                                        app.cfg.app_rules_enabled = !app.cfg.app_rules_enabled;
                                        app.evaluate_automation();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleBatterySaver => {
                                        app.cfg.battery_saver = !app.cfg.battery_saver;
                                        app.sync_engines();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::ToggleFgExcluded => {
                                        if let Some(exe) = app.fg_exe.clone() {
                                            app.cfg.toggle_excluded_app(&exe);
                                            app.cfg.app_rules_enabled = true;
                                            app.evaluate_automation();
                                            app.dirty_save = true;
                                            app.render_hud();
                                        }
                                    }
                                    HudCommand::OpenConfigFile => {
                                        let _ = Config::save_to(&app.cfg, &app.cfg_path);
                                        open_in_shell(&app.cfg_path);
                                    }
                                    HudCommand::ToggleSchedule => {
                                        app.cfg.schedule_enabled = !app.cfg.schedule_enabled;
                                        app.last_schedule_slot = None;
                                        app.evaluate_automation();
                                        app.dirty_save = true;
                                        app.render_hud();
                                    }
                                    HudCommand::CycleDayPreset => {
                                        app.cycle_schedule_preset(TimeSlot::Day);
                                    }
                                    HudCommand::CycleEveningPreset => {
                                        app.cycle_schedule_preset(TimeSlot::Evening);
                                    }
                                    HudCommand::CycleNightPreset => {
                                        app.cycle_schedule_preset(TimeSlot::Night);
                                    }
                                    HudCommand::ExitApp => unsafe {
                                        let _ =
                                            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                                    },
                                    HudCommand::SelectPreset(idx) => {
                                        if let Some(p) = app.presets.get(idx) {
                                            let id = p.id.clone();
                                            app.select_preset_by_id(&id);
                                        }
                                    }
                                    HudCommand::NewCustomPreset
                                    | HudCommand::RenameCustomPreset
                                    | HudCommand::ExportCube => {}
                                }
                            }
                        });
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = (wparam.0 & 0xFFFF) as u32;
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow_mut().as_mut() {
                    match cmd {
                        tray_cmd::TOGGLE_ENABLED => {
                            app.cfg.enabled = !app.cfg.enabled;
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::TOGGLE_HUD => {
                            let next = !app.hud.visible;
                            app.hud.set_visible(next);
                            if next {
                                app.render_hud();
                            }
                        }
                        tray_cmd::TOGGLE_SPLIT => {
                            app.cfg.split_preview = !app.cfg.split_preview;
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::TAKE_SHOT => app.take_screenshot(None),
                        tray_cmd::TAKE_SPLIT_SHOT => app.take_screenshot(Some(true)),
                        tray_cmd::TOGGLE_ALL_MONITORS => {
                            app.cfg.all_monitors = !app.cfg.all_monitors;
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::ENGINE_SHADER => {
                            app.cfg.engine = "shader".to_string();
                            app.ensure_shader_started();
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::ENGINE_MATRIX => {
                            app.cfg.engine = "matrix".to_string();
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::QUALITY_LOW => {
                            app.cfg.apply_quality_profile("low");
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::QUALITY_MED => {
                            app.cfg.apply_quality_profile("medium");
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::QUALITY_ULTRA => {
                            app.cfg.apply_quality_profile("ultra");
                            app.sync_engines();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::LANG_RU => {
                            app.cfg.language = "ru".to_string();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::LANG_EN => {
                            app.cfg.language = "en".to_string();
                            app.dirty_save = true;
                            app.render_hud();
                        }
                        tray_cmd::OPEN_LUTS => open_in_shell(&app.luts_dir),
                        tray_cmd::RELOAD_LUTS => app.reload_luts(),
                        tray_cmd::OPEN_CONFIG => open_in_shell(&app.cfg_path),
                        tray_cmd::TOGGLE_AUTOSTART => {
                            let _ = set_autostart(!is_autostart_enabled());
                            app.render_hud();
                        }
                        tray_cmd::EXIT => unsafe {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        },
                        c if c >= tray_cmd::PRESET_BASE => {
                            let idx = (c - tray_cmd::PRESET_BASE) as usize;
                            if let Some(p) = app.presets.get(idx) {
                                let id = p.id.clone();
                                app.select_preset_by_id(&id);
                            }
                        }
                        _ => {}
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow().as_ref() {
                    let _ = Config::save_to(&app.cfg, &app.cfg_path);
                }
            });
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_WATCH);
                let _ = UnregisterHotKey(Some(hwnd), HK_TOGGLE);
                let _ = UnregisterHotKey(Some(hwnd), HK_HUD);
                let _ = UnregisterHotKey(Some(hwnd), HK_SPLIT);
                let _ = UnregisterHotKey(Some(hwnd), HK_NEXT);
                let _ = UnregisterHotKey(Some(hwnd), HK_QUIT);
                let _ = UnregisterHotKey(Some(hwnd), HK_SHOT);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn open_in_shell(path: &Path) {
    let op = to_wide("open");
    let target = to_wide(&path.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const AUTOSTART_NAME: &str = "YoruLUT";

fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let value = to_wide(AUTOSTART_NAME);
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let res = RegQueryValueExW(hkey, PCWSTR(value.as_ptr()), None, None, None, None);
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        let subkey = to_wide(RUN_SUBKEY);
        let value = to_wide(AUTOSTART_NAME);
        let mut hkey = zeroed();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("RegOpenKeyExW: {e}"))?;

        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let wide = to_wide(&cmd);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, PCWSTR(value.as_ptr()), Some(0), REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(value.as_ptr()));
            Ok(())
        };
        let _ = RegCloseKey(hkey);
        res
    }
}
