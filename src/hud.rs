use crate::automation::TimeSlot;
use crate::config::Config;
use crate::d2d::{
    draw_text, fill_gradient_rounded, fill_rounded, stroke_gradient_rounded, stroke_rounded,
    to_wide, Align, D2dContext, LayeredCanvas, Rgba,
};
use crate::i18n::{strings, Lang};
use crate::lut::{hue_to_rgb, LutPresetInfo, PresetKind};
use std::mem::{size_of, zeroed};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW,
    GetWindowRect, PostMessageW, RegisterClassW, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, GWL_EXSTYLE, HTTRANSPARENT,
    HWND_TOPMOST, MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CLOSE,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

pub const WM_HUD_COMMAND: u32 = WM_APP + 50;
pub const WM_HUD_SLIDER: u32 = WM_APP + 51;
pub const WM_HUD_REDRAW: u32 = WM_APP + 52;
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudTab {
    FxAndLut = 0,
    ColorLab = 1,
    Quality = 2,
    Auto = 3,
}

pub struct AutoHudView<'a> {
    pub fg_exe: Option<&'a str>,
    pub fg_excluded: bool,
    pub on_battery: bool,
    pub time_slot: TimeSlot,
    pub monitor_count: usize,
    pub bypass_reason: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderId {
    LutIntensity = 0,
    Bloom = 1,
    Chromatic = 2,
    Scanlines = 3,
    Grain = 4,
    Vignette = 5,
    Contrast = 6,
    Vibrance = 7,
    ShadowHue = 8,
    ShadowAmt = 9,
    HighHue = 10,
    HighAmt = 11,
    Temperature = 12,
    Tint = 13,
    HueShift = 14,
    BlackLift = 15,
    Exposure = 16,
    Gamma = 17,
    Sharpness = 18,
    BloomThreshold = 19,
    Dither = 20,
    SplitPos = 21,
}

impl SliderId {
    pub fn from_usize(v: usize) -> Option<Self> {
        match v {
            0 => Some(Self::LutIntensity),
            1 => Some(Self::Bloom),
            2 => Some(Self::Chromatic),
            3 => Some(Self::Scanlines),
            4 => Some(Self::Grain),
            5 => Some(Self::Vignette),
            6 => Some(Self::Contrast),
            7 => Some(Self::Vibrance),
            8 => Some(Self::ShadowHue),
            9 => Some(Self::ShadowAmt),
            10 => Some(Self::HighHue),
            11 => Some(Self::HighAmt),
            12 => Some(Self::Temperature),
            13 => Some(Self::Tint),
            14 => Some(Self::HueShift),
            15 => Some(Self::BlackLift),
            16 => Some(Self::Exposure),
            17 => Some(Self::Gamma),
            18 => Some(Self::Sharpness),
            19 => Some(Self::BloomThreshold),
            20 => Some(Self::Dither),
            21 => Some(Self::SplitPos),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudCommand {
    ToggleEnabled,
    ToggleEngine,
    ToggleLang,
    ToggleSplit,
    OpenLutsFolder,
    ReloadLuts,
    ResetPreset,
    HideHud,
    TabFx,
    TabColor,
    TabQuality,
    TabAuto,
    NewCustomPreset,
    SaveCustomPreset,
    RenameCustomPreset,
    DeleteCustomPreset,
    ExportCube,
    CycleBaseLut,
    QualityLow,
    QualityMedium,
    QualityUltra,
    CycleFpsCap,
    CycleBloomQuality,
    ToggleProtectCenter,
    ToggleShowHudStart,
    ToggleAutostart,
    TakeScreenshot,
    TakeSplitScreenshot,
    OpenScreenshotsFolder,
    ToggleAllMonitors,
    TogglePauseFullscreen,
    ToggleAppRules,
    ToggleBatterySaver,
    ToggleFgExcluded,
    OpenConfigFile,
    ToggleSchedule,
    CycleDayPreset,
    CycleEveningPreset,
    CycleNightPreset,
    ExitApp,
    SelectPreset(usize),
}

#[derive(Debug, Clone)]
struct ButtonZone {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cmd: HudCommand,
}

#[derive(Debug, Clone)]
struct SliderZone {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    id: SliderId,
}

struct HudInputState {
    coord_hwnd: HWND,
    visible: bool,
    buttons: Vec<ButtonZone>,
    sliders: Vec<SliderZone>,
    hovered_btn: Option<HudCommand>,
    hovered_slider: Option<SliderId>,
    active_slider: Option<SliderId>,
    dragging_window: bool,
    drag_start_cursor: POINT,
    drag_start_win: POINT,
    header_h: f32,
    tracking_leave: bool,
}

struct HudFonts {
    scale: f32,
    header: IDWriteTextFormat,
    section: IDWriteTextFormat,
    pill: IDWriteTextFormat,
    label: IDWriteTextFormat,
    mono_right: IDWriteTextFormat,
    hint: IDWriteTextFormat,
}

impl HudFonts {
    fn new(ctx: &D2dContext, scale: f32) -> Option<Self> {
        Some(Self {
            scale,
            header: ctx.text_format("Montserrat", 12.0 * scale, 700, Align::Left).ok()?,
            section: ctx.text_format("Montserrat", 10.0 * scale, 600, Align::Left).ok()?,
            pill: ctx.text_format("Inter", 10.5 * scale, 500, Align::Center).ok()?,
            label: ctx.text_format("Inter", 11.0 * scale, 500, Align::Left).ok()?,
            mono_right: ctx.text_format("Cascadia Code", 10.5 * scale, 500, Align::Right).ok()?,
            hint: ctx.text_format("Cascadia Code", 9.0 * scale, 400, Align::Center).ok()?,
        })
    }
}

pub struct HudWindow {
    pub hwnd: HWND,
    canvas: LayeredCanvas,
    input: Arc<Mutex<HudInputState>>,
    fonts: Option<HudFonts>,
    pub visible: bool,
    pub active_tab: HudTab,
    pub status_notice: Option<String>,
    pos_x: i32,
    pos_y: i32,
    initialized_pos: bool,
}

impl HudWindow {
    pub fn new(coord_hwnd: HWND) -> Option<Self> {
        let class_w = to_wide("YoruLutHudWindow");
        let input = Arc::new(Mutex::new(HudInputState {
            coord_hwnd,
            visible: false,
            buttons: Vec::new(),
            sliders: Vec::new(),
            hovered_btn: None,
            hovered_slider: None,
            active_slider: None,
            dragging_window: false,
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
            header_h: 52.0,
            tracking_leave: false,
        }));

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(hud_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..zeroed()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT,
                PCWSTR(class_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                80,
                80,
                504,
                690,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .ok()?;

            let _ = EnableWindow(hwnd, false);
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            let raw = Arc::into_raw(Arc::clone(&input)) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw);

            let canvas = LayeredCanvas::new(536, 780)?;
            Some(Self {
                hwnd,
                canvas,
                input,
                fonts: None,
                visible: false,
                active_tab: HudTab::FxAndLut,
                status_notice: None,
                pos_x: 80,
                pos_y: 80,
                initialized_pos: false,
            })
        }
    }

    pub fn set_visible(&mut self, show: bool) {
        self.visible = show;
        if let Ok(mut g) = self.input.lock() {
            g.visible = show;
            if !show {
                g.dragging_window = false;
                g.active_slider = None;
                g.hovered_btn = None;
                g.hovered_slider = None;
            }
        }
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let new_ex = if show {
                ex & !(WS_EX_TRANSPARENT.0 as isize)
            } else {
                ex | (WS_EX_TRANSPARENT.0 as isize)
            };
            if new_ex != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new_ex);
            }
            if show {
                let _ = EnableWindow(self.hwnd, true);
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            } else {
                let _ = ReleaseCapture();
                let _ = EnableWindow(self.hwnd, false);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn ensure_above_overlay(&self) {
        if self.visible {
            unsafe {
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
        }
    }

    pub fn render(
        &mut self,
        ctx: &D2dContext,
        cfg: &Config,
        presets: &[LutPresetInfo],
        base_lut_label: &str,
        autostart_enabled: bool,
        auto_view: &AutoHudView<'_>,
    ) {
        if !self.visible {
            return;
        }
        let scale = unsafe {
            let d = GetDpiForSystem();
            if d == 0 {
                1.0
            } else {
                (d as f32 / 96.0).clamp(1.0, 2.5)
            }
        };
        if self
            .fonts
            .as_ref()
            .map(|f| (f.scale - scale).abs() > 0.01)
            .unwrap_or(true)
        {
            self.fonts = HudFonts::new(ctx, scale);
        }
        let Some(fonts) = &self.fonts else {
            return;
        };

        let lang = Lang::from_str(&cfg.language);
        let s = strings(lang);

        let pad = (16.0 * scale).round();
        let card_w = (500.0 * scale).round();
        let show_count = presets.len().clamp(1, 15);
        let preset_rows = show_count.div_ceil(3);
        let presets_h = (preset_rows as f32) * (28.0 * scale)
            + ((preset_rows.saturating_sub(1)) as f32) * (6.0 * scale);
        let custom_bar_h = 30.0 * scale;
        let tabs_h = 30.0 * scale;
        let body_h = match self.active_tab {
            HudTab::FxAndLut => 8.0 * (28.0 * scale),
            HudTab::ColorLab => 32.0 * scale + 8.0 * (28.0 * scale),
            HudTab::Quality => 3.0 * (30.0 * scale) + 6.0 * (28.0 * scale),
            HudTab::Auto => 280.0 * scale,
        };
        let card_h = (184.0 * scale + presets_h + custom_bar_h + tabs_h + body_h).round();
        let win_w = (card_w + pad * 2.0) as i32;
        let win_h = (card_h + pad * 2.0) as i32;

        if !self.initialized_pos {
            let work = primary_work_rect();
            self.pos_x = work.left + ((work.right - work.left) - win_w) / 2;
            self.pos_y = work.top + ((work.bottom - work.top) - win_h) / 2;
            self.initialized_pos = true;
        } else {
            let mut rc = RECT::default();
            unsafe {
                if GetWindowRect(self.hwnd, &mut rc).is_ok() {
                    self.pos_x = rc.left;
                    self.pos_y = rc.top;
                }
            }
        }

        let (hov_btn, hov_slider, act_slider) = self
            .input
            .lock()
            .map(|g| (g.hovered_btn, g.hovered_slider, g.active_slider))
            .unwrap_or((None, None, None));

        self.canvas.ensure_size(win_w, win_h);
        let mut buttons = Vec::new();
        let mut sliders = Vec::new();
        let active_tab = self.active_tab;
        let notice = self.status_notice.as_deref();

        self.canvas
            .render(ctx, self.hwnd, self.pos_x, self.pos_y, |rt| {
                let bg = Rgba::rgba(14, 18, 34, 0.93);
                let surface = Rgba::rgba(25, 33, 58, 0.90);
                let surface_hi = Rgba::rgba(36, 48, 84, 0.96);
                let cyan = Rgba::rgba(0, 240, 255, 1.0);
                let magenta = Rgba::rgba(255, 42, 133, 1.0);
                let peach = Rgba::rgba(246, 162, 128, 1.0);
                let amber = Rgba::rgba(252, 203, 135, 1.0);
                let text = Rgba::rgba(238, 244, 255, 1.0);
                let muted = Rgba::rgba(142, 158, 198, 1.0);
                let dark_ink = Rgba::rgba(12, 16, 30, 1.0);
                let r = 16.0 * scale;

                for i in (1..=3).rev() {
                    let sp = (i as f32) * 3.0 * scale;
                    fill_rounded(
                        rt,
                        pad - sp * 0.5,
                        pad + sp * 0.3,
                        card_w + sp,
                        card_h + sp * 0.7,
                        r + sp * 0.3,
                        Rgba::rgba(4, 6, 16, 0.22 / (i as f32)),
                    );
                }

                fill_rounded(rt, pad, pad, card_w, card_h, r, bg);
                stroke_gradient_rounded(
                    rt,
                    pad + 0.6 * scale,
                    pad + 0.6 * scale,
                    card_w - 1.2 * scale,
                    card_h - 1.2 * scale,
                    r,
                    1.25 * scale,
                    cyan.with_alpha(0.70),
                    magenta.with_alpha(0.65),
                );

                let ix = pad + 18.0 * scale;
                let iw = card_w - 36.0 * scale;
                let mut cy = pad + 14.0 * scale;

                // Header
                let hdr_h = 28.0 * scale;
                draw_text(
                    rt,
                    s.header_title,
                    &fonts.header,
                    ix,
                    cy,
                    172.0 * scale,
                    hdr_h,
                    text,
                );

                let close_sz = 24.0 * scale;
                let close_x = ix + iw - close_sz;
                let close_y = cy + 2.0 * scale;
                let close_hov = hov_btn == Some(HudCommand::HideHud);
                fill_rounded(
                    rt,
                    close_x,
                    close_y,
                    close_sz,
                    close_sz,
                    7.0 * scale,
                    if close_hov { surface_hi } else { surface },
                );
                draw_text(
                    rt,
                    "×",
                    &fonts.pill,
                    close_x,
                    close_y,
                    close_sz,
                    close_sz,
                    if close_hov { magenta } else { muted },
                );
                buttons.push(ButtonZone {
                    x: close_x,
                    y: close_y,
                    w: close_sz,
                    h: close_sz,
                    cmd: HudCommand::HideHud,
                });

                let eng_w = 88.0 * scale;
                let eng_x = close_x - eng_w - 6.0 * scale;
                let eng_hov = hov_btn == Some(HudCommand::ToggleEngine);
                let eng_lbl = if cfg.engine == "matrix" {
                    s.engine_matrix
                } else {
                    s.engine_shader
                };
                fill_rounded(
                    rt,
                    eng_x,
                    close_y,
                    eng_w,
                    close_sz,
                    7.0 * scale,
                    if eng_hov { surface_hi } else { surface },
                );
                stroke_rounded(
                    rt,
                    eng_x,
                    close_y,
                    eng_w,
                    close_sz,
                    7.0 * scale,
                    1.0,
                    cyan.with_alpha(0.35),
                );
                draw_text(rt, eng_lbl, &fonts.pill, eng_x, close_y, eng_w, close_sz, cyan);
                buttons.push(ButtonZone {
                    x: eng_x,
                    y: close_y,
                    w: eng_w,
                    h: close_sz,
                    cmd: HudCommand::ToggleEngine,
                });

                let on_w = 54.0 * scale;
                let on_x = eng_x - on_w - 6.0 * scale;
                let on_hov = hov_btn == Some(HudCommand::ToggleEnabled);
                if cfg.enabled {
                    fill_gradient_rounded(
                        rt,
                        on_x,
                        close_y,
                        on_w,
                        close_sz,
                        7.0 * scale,
                        cyan,
                        magenta,
                    );
                    draw_text(rt, s.on, &fonts.pill, on_x, close_y, on_w, close_sz, dark_ink);
                } else {
                    fill_rounded(
                        rt,
                        on_x,
                        close_y,
                        on_w,
                        close_sz,
                        7.0 * scale,
                        if on_hov { surface_hi } else { surface },
                    );
                    draw_text(rt, s.off, &fonts.pill, on_x, close_y, on_w, close_sz, muted);
                }
                buttons.push(ButtonZone {
                    x: on_x,
                    y: close_y,
                    w: on_w,
                    h: close_sz,
                    cmd: HudCommand::ToggleEnabled,
                });

                // Language pill (RU / EN)
                let lang_w = 34.0 * scale;
                let lang_x = on_x - lang_w - 6.0 * scale;
                let lang_hov = hov_btn == Some(HudCommand::ToggleLang);
                fill_rounded(
                    rt,
                    lang_x,
                    close_y,
                    lang_w,
                    close_sz,
                    7.0 * scale,
                    if lang_hov { surface_hi } else { surface },
                );
                draw_text(
                    rt,
                    if lang == Lang::Ru { "RU" } else { "EN" },
                    &fonts.pill,
                    lang_x,
                    close_y,
                    lang_w,
                    close_sz,
                    peach,
                );
                buttons.push(ButtonZone {
                    x: lang_x,
                    y: close_y,
                    w: lang_w,
                    h: close_sz,
                    cmd: HudCommand::ToggleLang,
                });

                // Quick Screenshot pill
                let shot_w = 48.0 * scale;
                let shot_x = lang_x - shot_w - 6.0 * scale;
                let shot_hov = hov_btn == Some(HudCommand::TakeScreenshot);
                fill_rounded(
                    rt,
                    shot_x,
                    close_y,
                    shot_w,
                    close_sz,
                    7.0 * scale,
                    if shot_hov { surface_hi } else { surface },
                );
                stroke_rounded(
                    rt,
                    shot_x,
                    close_y,
                    shot_w,
                    close_sz,
                    7.0 * scale,
                    1.0,
                    cyan.with_alpha(if shot_hov { 0.85 } else { 0.35 }),
                );
                draw_text(
                    rt,
                    s.btn_shot_hdr,
                    &fonts.pill,
                    shot_x,
                    close_y,
                    shot_w,
                    close_sz,
                    text,
                );
                buttons.push(ButtonZone {
                    x: shot_x,
                    y: close_y,
                    w: shot_w,
                    h: close_sz,
                    cmd: HudCommand::TakeScreenshot,
                });

                cy += hdr_h + 10.0 * scale;

                // Section header + status notice
                draw_text(
                    rt,
                    s.presets_hdr,
                    &fonts.section,
                    ix,
                    cy,
                    iw * 0.52,
                    16.0 * scale,
                    muted,
                );
                if let Some(msg) = notice {
                    draw_text(
                        rt,
                        msg,
                        &fonts.mono_right,
                        ix + iw * 0.50,
                        cy,
                        iw * 0.50,
                        16.0 * scale,
                        amber,
                    );
                } else if let Some(reason) = auto_view.bypass_reason {
                    let bmsg = format!("{}: {}", s.a_paused_prefix, reason);
                    draw_text(
                        rt,
                        &bmsg,
                        &fonts.mono_right,
                        ix + iw * 0.50,
                        cy,
                        iw * 0.50,
                        16.0 * scale,
                        peach,
                    );
                }
                cy += 20.0 * scale;

                // Preset grid
                let col_gap = 6.0 * scale;
                let btn_w = (iw - col_gap * 2.0) / 3.0;
                let btn_h = 28.0 * scale;
                let row_gap = 6.0 * scale;

                for idx in 0..show_count {
                    let row = idx / 3;
                    let col = idx % 3;
                    let bx = ix + (col as f32) * (btn_w + col_gap);
                    let by = cy + (row as f32) * (btn_h + row_gap);
                    let p = &presets[idx];
                    let is_active = cfg.preset == p.id;
                    let is_hov = hov_btn == Some(HudCommand::SelectPreset(idx));
                    let pr = 8.0 * scale;
                    let is_custom = p.kind == PresetKind::Custom;

                    fill_rounded(
                        rt,
                        bx,
                        by,
                        btn_w,
                        btn_h,
                        pr,
                        if is_active {
                            surface_hi
                        } else if is_hov {
                            surface.with_alpha(0.95)
                        } else {
                            surface.with_alpha(0.66)
                        },
                    );
                    if is_active {
                        stroke_gradient_rounded(
                            rt,
                            bx,
                            by,
                            btn_w,
                            btn_h,
                            pr,
                            1.2 * scale,
                            if is_custom { peach } else { cyan },
                            magenta,
                        );
                    } else if is_custom {
                        stroke_rounded(rt, bx, by, btn_w, btn_h, pr, 1.0, peach.with_alpha(0.35));
                    }

                    let label = if is_custom {
                        format!("★ {}", p.display_name)
                    } else {
                        p.display_name.clone()
                    };
                    draw_text(
                        rt,
                        &label,
                        &fonts.pill,
                        bx + 6.0 * scale,
                        by,
                        btn_w - 12.0 * scale,
                        btn_h,
                        if is_active {
                            if is_custom { peach } else { cyan }
                        } else {
                            text
                        },
                    );
                    buttons.push(ButtonZone {
                        x: bx,
                        y: by,
                        w: btn_w,
                        h: btn_h,
                        cmd: HudCommand::SelectPreset(idx),
                    });
                }

                cy += presets_h + 8.0 * scale;

                // Custom preset CRUD bar
                let is_custom_active = cfg.is_custom_active();
                let mut crud_items: Vec<(HudCommand, &str, bool)> =
                    vec![(HudCommand::NewCustomPreset, s.btn_new, true)];
                if is_custom_active {
                    crud_items.push((HudCommand::SaveCustomPreset, s.btn_save, false));
                    crud_items.push((HudCommand::RenameCustomPreset, s.btn_rename, false));
                    crud_items.push((HudCommand::DeleteCustomPreset, s.btn_del, false));
                }
                crud_items.push((HudCommand::ExportCube, s.btn_export, false));

                let crud_gap = 6.0 * scale;
                let crud_h = 26.0 * scale;
                let crud_w = (iw - crud_gap * ((crud_items.len() - 1) as f32)) / (crud_items.len() as f32);
                for (i, (cmd, lbl, accent)) in crud_items.into_iter().enumerate() {
                    let bx = ix + (i as f32) * (crud_w + crud_gap);
                    let is_hov = hov_btn == Some(cmd);
                    let is_del = cmd == HudCommand::DeleteCustomPreset;
                    fill_rounded(
                        rt,
                        bx,
                        cy,
                        crud_w,
                        crud_h,
                        7.0 * scale,
                        if is_hov { surface_hi } else { surface },
                    );
                    if accent {
                        stroke_rounded(
                            rt,
                            bx,
                            cy,
                            crud_w,
                            crud_h,
                            7.0 * scale,
                            1.0,
                            peach.with_alpha(0.55),
                        );
                    }
                    draw_text(
                        rt,
                        lbl,
                        &fonts.pill,
                        bx + 4.0 * scale,
                        cy,
                        crud_w - 8.0 * scale,
                        crud_h,
                        if accent {
                            peach
                        } else if is_del && is_hov {
                            magenta
                        } else {
                            text
                        },
                    );
                    buttons.push(ButtonZone {
                        x: bx,
                        y: cy,
                        w: crud_w,
                        h: crud_h,
                        cmd,
                    });
                }

                cy += custom_bar_h + 6.0 * scale;

                // 4-Tab Switcher
                let tab_gap = 6.0 * scale;
                let tab_w = (iw - tab_gap * 3.0) / 4.0;
                let tab_h = 26.0 * scale;
                for (idx, (tab, cmd, title)) in [
                    (HudTab::FxAndLut, HudCommand::TabFx, s.tab_fx),
                    (HudTab::ColorLab, HudCommand::TabColor, s.tab_color),
                    (HudTab::Quality, HudCommand::TabQuality, s.tab_quality),
                    (HudTab::Auto, HudCommand::TabAuto, s.tab_auto),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = ix + (idx as f32) * (tab_w + tab_gap);
                    let sel = active_tab == tab;
                    let is_hov = hov_btn == Some(cmd);
                    fill_rounded(
                        rt,
                        bx,
                        cy,
                        tab_w,
                        tab_h,
                        8.0 * scale,
                        if sel {
                            surface_hi
                        } else if is_hov {
                            surface
                        } else {
                            surface.with_alpha(0.55)
                        },
                    );
                    if sel {
                        stroke_gradient_rounded(rt, bx, cy, tab_w, tab_h, 8.0 * scale, 1.0, cyan, magenta);
                    }
                    draw_text(
                        rt,
                        title,
                        &fonts.pill,
                        bx,
                        cy,
                        tab_w,
                        tab_h,
                        if sel { cyan } else { muted },
                    );
                    buttons.push(ButtonZone {
                        x: bx,
                        y: cy,
                        w: tab_w,
                        h: tab_h,
                        cmd,
                    });
                }

                cy += tabs_h + 6.0 * scale;

                let is_matrix = cfg.engine == "matrix";
                let g = &cfg.grade;

                if active_tab == HudTab::ColorLab {
                    let row_h = 26.0 * scale;
                    let base_hov = hov_btn == Some(HudCommand::CycleBaseLut);
                    fill_rounded(
                        rt,
                        ix,
                        cy,
                        iw,
                        row_h,
                        8.0 * scale,
                        if base_hov { surface_hi } else { surface },
                    );
                    draw_text(
                        rt,
                        s.base_lut_lbl,
                        &fonts.label,
                        ix + 10.0 * scale,
                        cy,
                        210.0 * scale,
                        row_h,
                        muted,
                    );
                    draw_text(
                        rt,
                        base_lut_label,
                        &fonts.mono_right,
                        ix + 210.0 * scale,
                        cy,
                        iw - 220.0 * scale,
                        row_h,
                        cyan,
                    );
                    buttons.push(ButtonZone {
                        x: ix,
                        y: cy,
                        w: iw,
                        h: row_h,
                        cmd: HudCommand::CycleBaseLut,
                    });
                    cy += 32.0 * scale;
                } else if active_tab == HudTab::Quality {
                    // Row 1: Quality Profile pills (Eco / Balanced / Ultra)
                    let q_h = 25.0 * scale;
                    let lbl_w = 128.0 * scale;
                    draw_text(rt, s.q_preset_lbl, &fonts.label, ix, cy, lbl_w, q_h, muted);
                    let q_gap = 6.0 * scale;
                    let q_btn_w = (iw - lbl_w - q_gap * 2.0) / 3.0;
                    for (qi, (cmd, key, lbl)) in [
                        (HudCommand::QualityLow, "low", s.q_low),
                        (HudCommand::QualityMedium, "medium", s.q_med),
                        (HudCommand::QualityUltra, "ultra", s.q_ultra),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + lbl_w + (qi as f32) * (q_btn_w + q_gap);
                        let active = cfg.quality_preset == key;
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            q_btn_w,
                            q_h,
                            7.0 * scale,
                            if active || is_hov { surface_hi } else { surface },
                        );
                        if active {
                            stroke_rounded(rt, bx, cy, q_btn_w, q_h, 7.0 * scale, 1.0, cyan);
                        }
                        draw_text(
                            rt,
                            lbl,
                            &fonts.pill,
                            bx,
                            cy,
                            q_btn_w,
                            q_h,
                            if active { cyan } else { text },
                        );
                        buttons.push(ButtonZone {
                            x: bx,
                            y: cy,
                            w: q_btn_w,
                            h: q_h,
                            cmd,
                        });
                    }
                    cy += 30.0 * scale;

                    // Row 2: FPS Cap + Bloom Resolution
                    let half_gap = 6.0 * scale;
                    let half_w = (iw - half_gap) * 0.5;
                    let fps_str = if cfg.fps_cap == 0 {
                        format!("{}: {}", s.q_fps, s.q_fps_uncapped)
                    } else {
                        format!("{}: {}", s.q_fps, cfg.fps_cap)
                    };
                    let bloom_res_lbl = match cfg.bloom_quality {
                        0 => s.q_bloom_low,
                        2 => s.q_bloom_ultra,
                        _ => s.q_bloom_med,
                    };
                    let bloom_str = format!("{}: {}", s.q_bloom_res, bloom_res_lbl);
                    for (bi, (cmd, txt)) in [
                        (HudCommand::CycleFpsCap, fps_str),
                        (HudCommand::CycleBloomQuality, bloom_str),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + (bi as f32) * (half_w + half_gap);
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            half_w,
                            q_h,
                            7.0 * scale,
                            if is_hov { surface_hi } else { surface },
                        );
                        draw_text(rt, &txt, &fonts.pill, bx, cy, half_w, q_h, peach);
                        buttons.push(ButtonZone {
                            x: bx,
                            y: cy,
                            w: half_w,
                            h: q_h,
                            cmd,
                        });
                    }
                    cy += 30.0 * scale;

                    // Row 3: 3 Option Toggles
                    let t_gap = 6.0 * scale;
                    let t_w = (iw - t_gap * 2.0) / 3.0;
                    for (ti, (cmd, lbl, on)) in [
                        (HudCommand::ToggleProtectCenter, s.q_protect_center, cfg.protect_center_text),
                        (HudCommand::ToggleShowHudStart, s.q_show_hud_start, cfg.show_hud_on_start),
                        (HudCommand::ToggleAutostart, s.q_autostart, autostart_enabled),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + (ti as f32) * (t_w + t_gap);
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            t_w,
                            q_h,
                            7.0 * scale,
                            if on || is_hov { surface_hi } else { surface },
                        );
                        if on {
                            stroke_rounded(rt, bx, cy, t_w, q_h, 7.0 * scale, 1.0, cyan.with_alpha(0.6));
                        }
                        draw_text(
                            rt,
                            lbl,
                            &fonts.pill,
                            bx + 4.0 * scale,
                            cy,
                            t_w - 8.0 * scale,
                            q_h,
                            if on { cyan } else { muted },
                        );
                        buttons.push(ButtonZone {
                            x: bx,
                            y: cy,
                            w: t_w,
                            h: q_h,
                            cmd,
                        });
                    }
                    cy += 30.0 * scale;
                } else if active_tab == HudTab::Auto {
                    let row_h = 25.0 * scale;
                    let gap = 6.0 * scale;

                    draw_text(rt, s.a_capture_hdr, &fonts.section, ix, cy, iw, 16.0 * scale, muted);
                    cy += 18.0 * scale;

                    // Capture Row 1: All/Primary monitors + Screenshot
                    let half_w = (iw - gap) * 0.5;
                    let mon_lbl = if cfg.all_monitors {
                        format!("{} ({})", s.a_monitors_all, auto_view.monitor_count)
                    } else {
                        s.a_monitors_primary.to_string()
                    };
                    for (ci, (cmd, txt, lit)) in [
                        (HudCommand::ToggleAllMonitors, mon_lbl, cfg.all_monitors),
                        (HudCommand::TakeScreenshot, s.a_take_shot.to_string(), false),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + (ci as f32) * (half_w + gap);
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            half_w,
                            row_h,
                            7.0 * scale,
                            if lit || is_hov { surface_hi } else { surface },
                        );
                        if lit {
                            stroke_rounded(rt, bx, cy, half_w, row_h, 7.0 * scale, 1.0, cyan.with_alpha(0.65));
                        } else if ci == 1 {
                            stroke_rounded(rt, bx, cy, half_w, row_h, 7.0 * scale, 1.0, peach.with_alpha(0.55));
                        }
                        draw_text(
                            rt,
                            &txt,
                            &fonts.pill,
                            bx + 4.0 * scale,
                            cy,
                            half_w - 8.0 * scale,
                            row_h,
                            if lit { cyan } else if ci == 1 { peach } else { text },
                        );
                        buttons.push(ButtonZone { x: bx, y: cy, w: half_w, h: row_h, cmd });
                    }
                    cy += 30.0 * scale;

                    // Capture Row 2: Split screenshot + screenshots/ folder
                    for (ci, (cmd, txt)) in [
                        (HudCommand::TakeSplitScreenshot, s.a_take_split_shot),
                        (HudCommand::OpenScreenshotsFolder, s.a_open_shots),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + (ci as f32) * (half_w + gap);
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            half_w,
                            row_h,
                            7.0 * scale,
                            if is_hov { surface_hi } else { surface },
                        );
                        draw_text(rt, txt, &fonts.pill, bx + 4.0 * scale, cy, half_w - 8.0 * scale, row_h, text);
                        buttons.push(ButtonZone { x: bx, y: cy, w: half_w, h: row_h, cmd });
                    }
                    cy += 32.0 * scale;

                    // Rules Section
                    draw_text(rt, s.a_rules_hdr, &fonts.section, ix, cy, iw, 16.0 * scale, muted);
                    cy += 18.0 * scale;

                    let tri_w = (iw - gap * 2.0) / 3.0;
                    for (ti, (cmd, lbl, on)) in [
                        (HudCommand::TogglePauseFullscreen, s.a_pause_fs, cfg.pause_on_fullscreen),
                        (HudCommand::ToggleAppRules, s.a_app_rules, cfg.app_rules_enabled),
                        (HudCommand::ToggleBatterySaver, s.a_battery, cfg.battery_saver),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let bx = ix + (ti as f32) * (tri_w + gap);
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            bx,
                            cy,
                            tri_w,
                            row_h,
                            7.0 * scale,
                            if on || is_hov { surface_hi } else { surface },
                        );
                        if on {
                            stroke_rounded(rt, bx, cy, tri_w, row_h, 7.0 * scale, 1.0, cyan.with_alpha(0.65));
                        }
                        draw_text(
                            rt,
                            lbl,
                            &fonts.pill,
                            bx + 4.0 * scale,
                            cy,
                            tri_w - 8.0 * scale,
                            row_h,
                            if on { cyan } else { muted },
                        );
                        buttons.push(ButtonZone { x: bx, y: cy, w: tri_w, h: row_h, cmd });
                    }
                    cy += 30.0 * scale;

                    // Foreground quick-exclude + open config.toml
                    let left_w = iw * 0.64;
                    let right_w = iw - left_w - gap;
                    let fg_lbl = if let Some(exe) = auto_view.fg_exe {
                        if auto_view.fg_excluded {
                            format!("{}: {}", s.a_exclude_rem, exe)
                        } else {
                            format!("{}: {}", s.a_exclude_add, exe)
                        }
                    } else {
                        s.a_exclude_none.to_string()
                    };
                    let fg_hov = hov_btn == Some(HudCommand::ToggleFgExcluded);
                    fill_rounded(
                        rt,
                        ix,
                        cy,
                        left_w,
                        row_h,
                        7.0 * scale,
                        if fg_hov || auto_view.fg_excluded { surface_hi } else { surface },
                    );
                    if auto_view.fg_excluded {
                        stroke_rounded(rt, ix, cy, left_w, row_h, 7.0 * scale, 1.0, magenta.with_alpha(0.65));
                    }
                    draw_text(
                        rt,
                        &fg_lbl,
                        &fonts.pill,
                        ix + 6.0 * scale,
                        cy,
                        left_w - 12.0 * scale,
                        row_h,
                        if auto_view.fg_excluded { magenta } else if auto_view.fg_exe.is_some() { text } else { muted },
                    );
                    buttons.push(ButtonZone {
                        x: ix,
                        y: cy,
                        w: left_w,
                        h: row_h,
                        cmd: HudCommand::ToggleFgExcluded,
                    });

                    let cfg_x = ix + left_w + gap;
                    let cfg_hov = hov_btn == Some(HudCommand::OpenConfigFile);
                    fill_rounded(rt, cfg_x, cy, right_w, row_h, 7.0 * scale, if cfg_hov { surface_hi } else { surface });
                    draw_text(rt, s.a_open_cfg, &fonts.pill, cfg_x + 4.0 * scale, cy, right_w - 8.0 * scale, row_h, text);
                    buttons.push(ButtonZone {
                        x: cfg_x,
                        y: cy,
                        w: right_w,
                        h: row_h,
                        cmd: HudCommand::OpenConfigFile,
                    });
                    cy += 32.0 * scale;

                    // Schedule section
                    draw_text(rt, s.a_sched_hdr, &fonts.section, ix, cy, iw, 16.0 * scale, muted);
                    cy += 18.0 * scale;

                    let s_left_w = iw * 0.45;
                    let s_right_w = iw - s_left_w - gap;
                    let sched_hov = hov_btn == Some(HudCommand::ToggleSchedule);
                    fill_rounded(
                        rt,
                        ix,
                        cy,
                        s_left_w,
                        row_h,
                        7.0 * scale,
                        if cfg.schedule_enabled || sched_hov { surface_hi } else { surface },
                    );
                    if cfg.schedule_enabled {
                        stroke_rounded(rt, ix, cy, s_left_w, row_h, 7.0 * scale, 1.0, cyan.with_alpha(0.7));
                    }
                    draw_text(
                        rt,
                        if cfg.schedule_enabled { s.a_sched_on } else { s.a_sched_off },
                        &fonts.pill,
                        ix + 4.0 * scale,
                        cy,
                        s_left_w - 8.0 * scale,
                        row_h,
                        if cfg.schedule_enabled { cyan } else { muted },
                    );
                    buttons.push(ButtonZone {
                        x: ix,
                        y: cy,
                        w: s_left_w,
                        h: row_h,
                        cmd: HudCommand::ToggleSchedule,
                    });

                    let slot_lbl = match auto_view.time_slot {
                        TimeSlot::Day => s.a_slot_day,
                        TimeSlot::Evening => s.a_slot_eve,
                        TimeSlot::Night => s.a_slot_night,
                    };
                    let pwr_lbl = if auto_view.on_battery { s.a_power_bat } else { s.a_power_ac };
                    let info_txt = format!("{} · {}", slot_lbl, pwr_lbl);
                    fill_rounded(rt, ix + s_left_w + gap, cy, s_right_w, row_h, 7.0 * scale, surface.with_alpha(0.55));
                    draw_text(
                        rt,
                        &info_txt,
                        &fonts.pill,
                        ix + s_left_w + gap + 4.0 * scale,
                        cy,
                        s_right_w - 8.0 * scale,
                        row_h,
                        amber,
                    );
                    cy += 30.0 * scale;

                    let find_name = |id: &str| -> String {
                        presets
                            .iter()
                            .find(|p| p.id == id)
                            .map(|p| {
                                if p.kind == PresetKind::Custom {
                                    format!("★ {}", p.display_name)
                                } else {
                                    p.display_name.clone()
                                }
                            })
                            .unwrap_or_else(|| id.to_string())
                    };
                    let slot_rows = [
                        (
                            HudCommand::CycleDayPreset,
                            format!("{} ({:02}:00)", s.a_slot_day, cfg.day_start_hour),
                            find_name(&cfg.day_preset),
                            auto_view.time_slot == TimeSlot::Day,
                        ),
                        (
                            HudCommand::CycleEveningPreset,
                            format!("{} ({:02}:00)", s.a_slot_eve, cfg.evening_start_hour),
                            find_name(&cfg.evening_preset),
                            auto_view.time_slot == TimeSlot::Evening,
                        ),
                        (
                            HudCommand::CycleNightPreset,
                            format!("{} ({:02}:00)", s.a_slot_night, cfg.night_start_hour),
                            find_name(&cfg.night_preset),
                            auto_view.time_slot == TimeSlot::Night,
                        ),
                    ];
                    let srow_h = 22.0 * scale;
                    for (cmd, left_lbl, right_lbl, is_cur) in slot_rows {
                        let is_hov = hov_btn == Some(cmd);
                        fill_rounded(
                            rt,
                            ix,
                            cy,
                            iw,
                            srow_h,
                            6.0 * scale,
                            if is_hov { surface_hi } else { surface },
                        );
                        if is_cur && cfg.schedule_enabled {
                            stroke_rounded(rt, ix, cy, iw, srow_h, 6.0 * scale, 1.0, cyan.with_alpha(0.55));
                        }
                        draw_text(
                            rt,
                            &left_lbl,
                            &fonts.label,
                            ix + 8.0 * scale,
                            cy,
                            150.0 * scale,
                            srow_h,
                            if is_cur { amber } else { muted },
                        );
                        draw_text(
                            rt,
                            &right_lbl,
                            &fonts.mono_right,
                            ix + 160.0 * scale,
                            cy,
                            iw - 168.0 * scale,
                            srow_h,
                            if is_cur && cfg.schedule_enabled { cyan } else { text },
                        );
                        buttons.push(ButtonZone { x: ix, y: cy, w: iw, h: srow_h, cmd });
                        cy += 24.0 * scale;
                    }
                }

                // Sliders for active tab
                let rows: Vec<(SliderId, &str, f32, String, bool, Option<Rgba>)> =
                    match active_tab {
                        HudTab::FxAndLut => vec![
                            (
                                SliderId::LutIntensity,
                                s.s_lut_strength,
                                g.lut_intensity,
                                format!("{:.0}%", g.lut_intensity * 100.0),
                                true,
                                None,
                            ),
                            (
                                SliderId::Bloom,
                                s.s_bloom,
                                g.bloom,
                                format!("{:.0}%", g.bloom * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Chromatic,
                                s.s_chromatic,
                                g.chromatic_aberration,
                                format!("{:.0}%", g.chromatic_aberration * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Scanlines,
                                s.s_scanlines,
                                g.scanlines,
                                format!("{:.0}%", g.scanlines * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Grain,
                                s.s_grain,
                                g.grain,
                                format!("{:.0}%", g.grain * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Vignette,
                                s.s_vignette,
                                g.vignette,
                                format!("{:.0}%", g.vignette * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Contrast,
                                s.s_contrast,
                                ((g.contrast - 0.7) / 0.8).clamp(0.0, 1.0),
                                format!("{:.0}%", g.contrast * 100.0),
                                true,
                                None,
                            ),
                            (
                                SliderId::Vibrance,
                                s.s_vibrance,
                                ((g.vibrance + 0.5) / 1.3).clamp(0.0, 1.0),
                                format!("{:+.0}%", g.vibrance * 100.0),
                                true,
                                None,
                            ),
                        ],
                        HudTab::ColorLab => {
                            let sh = hue_to_rgb(g.shadow_hue);
                            let hh = hue_to_rgb(g.high_hue);
                            vec![
                                (
                                    SliderId::ShadowHue,
                                    s.s_shadow_hue,
                                    g.shadow_hue,
                                    format!("{:.0}°", g.shadow_hue * 360.0),
                                    true,
                                    Some(Rgba { r: sh[0], g: sh[1], b: sh[2], a: 1.0 }),
                                ),
                                (
                                    SliderId::ShadowAmt,
                                    s.s_shadow_amt,
                                    g.shadow_amt,
                                    format!("{:.0}%", g.shadow_amt * 100.0),
                                    true,
                                    None,
                                ),
                                (
                                    SliderId::HighHue,
                                    s.s_high_hue,
                                    g.high_hue,
                                    format!("{:.0}°", g.high_hue * 360.0),
                                    true,
                                    Some(Rgba { r: hh[0], g: hh[1], b: hh[2], a: 1.0 }),
                                ),
                                (
                                    SliderId::HighAmt,
                                    s.s_high_amt,
                                    g.high_amt,
                                    format!("{:.0}%", g.high_amt * 100.0),
                                    true,
                                    None,
                                ),
                                (
                                    SliderId::Temperature,
                                    s.s_temp,
                                    (g.temperature + 1.0) * 0.5,
                                    format!("{:+.0}", g.temperature * 100.0),
                                    true,
                                    None,
                                ),
                                (
                                    SliderId::Tint,
                                    s.s_tint,
                                    (g.tint + 1.0) * 0.5,
                                    format!("{:+.0}", g.tint * 100.0),
                                    true,
                                    None,
                                ),
                                (
                                    SliderId::HueShift,
                                    s.s_hue_shift,
                                    g.hue_shift + 0.5,
                                    format!("{:+.0}°", g.hue_shift * 360.0),
                                    true,
                                    None,
                                ),
                                (
                                    SliderId::BlackLift,
                                    s.s_black_lift,
                                    (g.black_lift / 0.25).clamp(0.0, 1.0),
                                    format!("{:.0}%", (g.black_lift / 0.25) * 100.0),
                                    true,
                                    None,
                                ),
                            ]
                        }
                        HudTab::Quality => vec![
                            (
                                SliderId::Exposure,
                                s.s_exposure,
                                (g.exposure + 0.5).clamp(0.0, 1.0),
                                format!("{:+.0}%", g.exposure * 100.0),
                                true,
                                None,
                            ),
                            (
                                SliderId::Gamma,
                                s.s_gamma,
                                ((g.gamma - 0.75) / 0.60).clamp(0.0, 1.0),
                                format!("{:.2}", g.gamma),
                                true,
                                None,
                            ),
                            (
                                SliderId::Sharpness,
                                s.s_sharpness,
                                g.sharpness,
                                format!("{:.0}%", g.sharpness * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::BloomThreshold,
                                s.s_bloom_thresh,
                                ((g.bloom_threshold - 0.25) / 0.70).clamp(0.0, 1.0),
                                format!("{:.0}%", g.bloom_threshold * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::Dither,
                                s.s_dither,
                                g.dither,
                                format!("{:.0}%", g.dither * 100.0),
                                !is_matrix,
                                None,
                            ),
                            (
                                SliderId::SplitPos,
                                s.s_split_pos,
                                ((cfg.split_pos - 0.05) / 0.90).clamp(0.0, 1.0),
                                format!("{:.0}%", cfg.split_pos * 100.0),
                                !is_matrix,
                                None,
                            ),
                        ],
                        HudTab::Auto => Vec::new(),
                    };

                let label_w = 134.0 * scale;
                let val_w = 50.0 * scale;
                let row_h = 28.0 * scale;

                for (id, name, norm, val_str, active_in_mode, swatch) in rows {
                    let swatch_space = if swatch.is_some() { 18.0 * scale } else { 0.0 };
                    let track_x = ix + label_w + swatch_space + 6.0 * scale;
                    let track_w =
                        (iw - label_w - swatch_space - val_w - 12.0 * scale).max(70.0 * scale);

                    draw_text(
                        rt,
                        name,
                        &fonts.label,
                        ix,
                        cy,
                        label_w,
                        row_h,
                        if active_in_mode {
                            text
                        } else {
                            muted.with_alpha(0.5)
                        },
                    );

                    if let Some(sw) = swatch {
                        let sw_sz = 12.0 * scale;
                        fill_rounded(
                            rt,
                            ix + label_w + 2.0 * scale,
                            cy + (row_h - sw_sz) * 0.5,
                            sw_sz,
                            sw_sz,
                            sw_sz * 0.5,
                            sw,
                        );
                        stroke_rounded(
                            rt,
                            ix + label_w + 2.0 * scale,
                            cy + (row_h - sw_sz) * 0.5,
                            sw_sz,
                            sw_sz,
                            sw_sz * 0.5,
                            1.0,
                            text.with_alpha(0.55),
                        );
                    }

                    let ty = cy + (row_h - 6.0 * scale) * 0.5;
                    let th = 6.0 * scale;
                    fill_rounded(rt, track_x, ty, track_w, th, th * 0.5, surface);

                    let fill_w = (track_w * norm).max(th);
                    if active_in_mode {
                        let (c0, c1) = match swatch {
                            Some(sw) => (sw, sw),
                            None => (cyan, magenta),
                        };
                        fill_gradient_rounded(rt, track_x, ty, fill_w, th, th * 0.5, c0, c1);
                    } else {
                        fill_rounded(
                            rt,
                            track_x,
                            ty,
                            fill_w,
                            th,
                            th * 0.5,
                            muted.with_alpha(0.35),
                        );
                    }

                    let knob_r = if act_slider == Some(id) || hov_slider == Some(id) {
                        6.8 * scale
                    } else {
                        5.2 * scale
                    };
                    let kx = (track_x + track_w * norm) - knob_r;
                    let ky = cy + row_h * 0.5 - knob_r;
                    fill_rounded(
                        rt,
                        kx,
                        ky,
                        knob_r * 2.0,
                        knob_r * 2.0,
                        knob_r,
                        if active_in_mode { text } else { muted },
                    );

                    draw_text(
                        rt,
                        &val_str,
                        &fonts.mono_right,
                        track_x + track_w + 6.0 * scale,
                        cy,
                        val_w,
                        row_h,
                        if active_in_mode {
                            peach
                        } else {
                            muted.with_alpha(0.5)
                        },
                    );

                    if active_in_mode {
                        sliders.push(SliderZone {
                            x: track_x - 6.0 * scale,
                            y: cy,
                            w: track_w + 12.0 * scale,
                            h: row_h,
                            id,
                        });
                    }
                    cy += row_h;
                }

                cy += 10.0 * scale;

                // Bottom utility bar (includes explicit Exit App button)
                let b_gap = 6.0 * scale;
                let act_w = (iw - b_gap * 4.0) / 5.0;
                let act_h = 28.0 * scale;
                let bottom_cmds = [
                    (
                        HudCommand::ToggleSplit,
                        if cfg.split_preview {
                            s.btn_split_on
                        } else {
                            s.btn_split_off
                        },
                        cfg.split_preview,
                        false,
                    ),
                    (HudCommand::OpenLutsFolder, s.btn_open_luts, false, false),
                    (HudCommand::ReloadLuts, s.btn_reload, false, false),
                    (HudCommand::ResetPreset, s.btn_reset, false, false),
                    (HudCommand::ExitApp, s.btn_exit_app, false, true),
                ];

                for (idx, (cmd, lbl, lit, is_exit)) in bottom_cmds.into_iter().enumerate() {
                    let bx = ix + (idx as f32) * (act_w + b_gap);
                    let is_hov = hov_btn == Some(cmd);
                    fill_rounded(
                        rt,
                        bx,
                        cy,
                        act_w,
                        act_h,
                        8.0 * scale,
                        if lit || is_hov { surface_hi } else { surface },
                    );
                    if lit {
                        stroke_rounded(rt, bx, cy, act_w, act_h, 8.0 * scale, 1.0 * scale, cyan);
                    } else if is_exit {
                        stroke_rounded(
                            rt,
                            bx,
                            cy,
                            act_w,
                            act_h,
                            8.0 * scale,
                            1.0 * scale,
                            magenta.with_alpha(if is_hov { 0.9 } else { 0.55 }),
                        );
                    }
                    draw_text(
                        rt,
                        lbl,
                        &fonts.pill,
                        bx + 4.0 * scale,
                        cy,
                        act_w - 8.0 * scale,
                        act_h,
                        if lit {
                            cyan
                        } else if is_exit {
                            magenta
                        } else {
                            text
                        },
                    );
                    buttons.push(ButtonZone {
                        x: bx,
                        y: cy,
                        w: act_w,
                        h: act_h,
                        cmd,
                    });
                }

                cy += act_h + 9.0 * scale;
                draw_text(
                    rt,
                    s.hint_hotkeys,
                    &fonts.hint,
                    ix,
                    cy,
                    iw,
                    16.0 * scale,
                    muted,
                );
            });

        if let Ok(mut g) = self.input.lock() {
            g.buttons = buttons;
            g.sliders = sliders;
            g.header_h = pad + 48.0 * scale;
        }
    }
}

impl Drop for HudWindow {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA);
            if ptr != 0 {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = Arc::from_raw(ptr as *const Mutex<HudInputState>);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn primary_work_rect() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

fn encode_cmd(cmd: HudCommand) -> usize {
    match cmd {
        HudCommand::ToggleEnabled => 1,
        HudCommand::ToggleEngine => 2,
        HudCommand::ToggleLang => 3,
        HudCommand::ToggleSplit => 4,
        HudCommand::OpenLutsFolder => 5,
        HudCommand::ReloadLuts => 6,
        HudCommand::ResetPreset => 7,
        HudCommand::HideHud => 8,
        HudCommand::TabFx => 9,
        HudCommand::TabColor => 10,
        HudCommand::TabQuality => 11,
        HudCommand::TabAuto => 27,
        HudCommand::NewCustomPreset => 12,
        HudCommand::SaveCustomPreset => 13,
        HudCommand::RenameCustomPreset => 14,
        HudCommand::DeleteCustomPreset => 15,
        HudCommand::ExportCube => 16,
        HudCommand::CycleBaseLut => 17,
        HudCommand::QualityLow => 18,
        HudCommand::QualityMedium => 19,
        HudCommand::QualityUltra => 20,
        HudCommand::CycleFpsCap => 21,
        HudCommand::CycleBloomQuality => 22,
        HudCommand::ToggleProtectCenter => 23,
        HudCommand::ToggleShowHudStart => 24,
        HudCommand::ToggleAutostart => 25,
        HudCommand::ExitApp => 26,
        HudCommand::TakeScreenshot => 28,
        HudCommand::TakeSplitScreenshot => 29,
        HudCommand::OpenScreenshotsFolder => 30,
        HudCommand::ToggleAllMonitors => 31,
        HudCommand::TogglePauseFullscreen => 32,
        HudCommand::ToggleAppRules => 33,
        HudCommand::ToggleBatterySaver => 34,
        HudCommand::ToggleFgExcluded => 35,
        HudCommand::OpenConfigFile => 36,
        HudCommand::ToggleSchedule => 37,
        HudCommand::CycleDayPreset => 38,
        HudCommand::CycleEveningPreset => 39,
        HudCommand::CycleNightPreset => 40,
        HudCommand::SelectPreset(i) => 100 + i,
    }
}

pub fn decode_cmd(v: usize) -> Option<HudCommand> {
    match v {
        1 => Some(HudCommand::ToggleEnabled),
        2 => Some(HudCommand::ToggleEngine),
        3 => Some(HudCommand::ToggleLang),
        4 => Some(HudCommand::ToggleSplit),
        5 => Some(HudCommand::OpenLutsFolder),
        6 => Some(HudCommand::ReloadLuts),
        7 => Some(HudCommand::ResetPreset),
        8 => Some(HudCommand::HideHud),
        9 => Some(HudCommand::TabFx),
        10 => Some(HudCommand::TabColor),
        11 => Some(HudCommand::TabQuality),
        27 => Some(HudCommand::TabAuto),
        12 => Some(HudCommand::NewCustomPreset),
        13 => Some(HudCommand::SaveCustomPreset),
        14 => Some(HudCommand::RenameCustomPreset),
        15 => Some(HudCommand::DeleteCustomPreset),
        16 => Some(HudCommand::ExportCube),
        17 => Some(HudCommand::CycleBaseLut),
        18 => Some(HudCommand::QualityLow),
        19 => Some(HudCommand::QualityMedium),
        20 => Some(HudCommand::QualityUltra),
        21 => Some(HudCommand::CycleFpsCap),
        22 => Some(HudCommand::CycleBloomQuality),
        23 => Some(HudCommand::ToggleProtectCenter),
        24 => Some(HudCommand::ToggleShowHudStart),
        25 => Some(HudCommand::ToggleAutostart),
        26 => Some(HudCommand::ExitApp),
        28 => Some(HudCommand::TakeScreenshot),
        29 => Some(HudCommand::TakeSplitScreenshot),
        30 => Some(HudCommand::OpenScreenshotsFolder),
        31 => Some(HudCommand::ToggleAllMonitors),
        32 => Some(HudCommand::TogglePauseFullscreen),
        33 => Some(HudCommand::ToggleAppRules),
        34 => Some(HudCommand::ToggleBatterySaver),
        35 => Some(HudCommand::ToggleFgExcluded),
        36 => Some(HudCommand::OpenConfigFile),
        37 => Some(HudCommand::ToggleSchedule),
        38 => Some(HudCommand::CycleDayPreset),
        39 => Some(HudCommand::CycleEveningPreset),
        40 => Some(HudCommand::CycleNightPreset),
        100..=199 => Some(HudCommand::SelectPreset(v - 100)),
        _ => None,
    }
}

unsafe extern "system" fn hud_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state_arc = unsafe { &*(ptr as *const Mutex<HudInputState>) };

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let visible = state_arc.lock().map(|st| st.visible).unwrap_or(false);
            if !visible {
                return LRESULT(HTTRANSPARENT as isize);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            if let Ok(st) = state_arc.lock() {
                unsafe {
                    let _ = PostMessageW(
                        Some(st.coord_hwnd),
                        WM_HUD_COMMAND,
                        WPARAM(encode_cmd(HudCommand::HideHud)),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let visible = state_arc.lock().map(|st| st.visible).unwrap_or(false);
            if !visible {
                return LRESULT(0);
            }
            let lx = ((lparam.0 as usize) & 0xFFFF) as i16 as f32;
            let ly = (((lparam.0 as usize) >> 16) & 0xFFFF) as i16 as f32;

            let mut drag_move = None;
            let mut slider_update: Option<(HWND, SliderId, f32)> = None;
            let mut redraw_coord = None;

            if let Ok(mut st) = state_arc.lock() {
                if st.dragging_window {
                    let mut cur = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cur);
                    }
                    let nx = st.drag_start_win.x + (cur.x - st.drag_start_cursor.x);
                    let ny = st.drag_start_win.y + (cur.y - st.drag_start_cursor.y);
                    drag_move = Some((hwnd, nx, ny));
                } else if let Some(sid) = st.active_slider {
                    if let Some(zone) = st.sliders.iter().find(|z| z.id == sid) {
                        let pad = 6.0;
                        let usable_w = (zone.w - pad * 2.0).max(1.0);
                        let t = ((lx - (zone.x + pad)) / usable_w).clamp(0.0, 1.0);
                        slider_update = Some((st.coord_hwnd, sid, t));
                    }
                } else {
                    if !st.tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        unsafe {
                            let _ = TrackMouseEvent(&mut tme);
                        }
                        st.tracking_leave = true;
                    }
                    let nb = st
                        .buttons
                        .iter()
                        .find(|b| lx >= b.x && lx <= b.x + b.w && ly >= b.y && ly <= b.y + b.h)
                        .map(|b| b.cmd);
                    let ns = st
                        .sliders
                        .iter()
                        .find(|s| lx >= s.x && lx <= s.x + s.w && ly >= s.y && ly <= s.y + s.h)
                        .map(|s| s.id);
                    if nb != st.hovered_btn || ns != st.hovered_slider {
                        st.hovered_btn = nb;
                        st.hovered_slider = ns;
                        redraw_coord = Some(st.coord_hwnd);
                    }
                }
            }

            if let Some((target, nx, ny)) = drag_move {
                unsafe {
                    let _ = SetWindowPos(
                        target,
                        None,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            } else if let Some((coord, sid, t)) = slider_update {
                let pct = (t * 1000.0).round() as isize;
                unsafe {
                    let _ = PostMessageW(Some(coord), WM_HUD_SLIDER, WPARAM(sid as usize), LPARAM(pct));
                }
            } else if let Some(coord) = redraw_coord {
                unsafe {
                    let _ = PostMessageW(Some(coord), WM_HUD_REDRAW, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut redraw = None;
            if let Ok(mut st) = state_arc.lock() {
                st.tracking_leave = false;
                if st.hovered_btn.take().is_some() || st.hovered_slider.take().is_some() {
                    redraw = Some(st.coord_hwnd);
                }
            }
            if let Some(coord) = redraw {
                unsafe {
                    let _ = PostMessageW(Some(coord), WM_HUD_REDRAW, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let visible = state_arc.lock().map(|st| st.visible).unwrap_or(false);
            if !visible {
                return LRESULT(0);
            }
            let lx = ((lparam.0 as usize) & 0xFFFF) as i16 as f32;
            let ly = (((lparam.0 as usize) >> 16) & 0xFFFF) as i16 as f32;
            let mut capture = false;
            let mut slider_hit: Option<(HWND, SliderId, f32)> = None;
            let mut btn_hit: Option<(HWND, HudCommand)> = None;

            if let Ok(mut st) = state_arc.lock() {
                if let Some(b) = st
                    .buttons
                    .iter()
                    .find(|b| lx >= b.x && lx <= b.x + b.w && ly >= b.y && ly <= b.y + b.h)
                {
                    btn_hit = Some((st.coord_hwnd, b.cmd));
                } else if let Some(zone) = st
                    .sliders
                    .iter()
                    .find(|s| lx >= s.x && lx <= s.x + s.w && ly >= s.y && ly <= s.y + s.h)
                    .cloned()
                {
                    st.active_slider = Some(zone.id);
                    let pad = 6.0;
                    let usable_w = (zone.w - pad * 2.0).max(1.0);
                    let t = ((lx - (zone.x + pad)) / usable_w).clamp(0.0, 1.0);
                    slider_hit = Some((st.coord_hwnd, zone.id, t));
                    capture = true;
                } else if ly <= st.header_h {
                    let mut cur = POINT::default();
                    let mut rc = RECT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cur);
                        let _ = GetWindowRect(hwnd, &mut rc);
                    }
                    st.dragging_window = true;
                    st.drag_start_cursor = cur;
                    st.drag_start_win = POINT {
                        x: rc.left,
                        y: rc.top,
                    };
                    capture = true;
                }
            }

            if capture {
                unsafe {
                    let _ = SetCapture(hwnd);
                }
            }
            if let Some((coord, cmd)) = btn_hit {
                unsafe {
                    let _ = PostMessageW(Some(coord), WM_HUD_COMMAND, WPARAM(encode_cmd(cmd)), LPARAM(0));
                }
            } else if let Some((coord, sid, t)) = slider_hit {
                let pct = (t * 1000.0).round() as isize;
                unsafe {
                    let _ = PostMessageW(Some(coord), WM_HUD_SLIDER, WPARAM(sid as usize), LPARAM(pct));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut release = false;
            if let Ok(mut st) = state_arc.lock() {
                if st.dragging_window || st.active_slider.is_some() {
                    st.dragging_window = false;
                    st.active_slider = None;
                    release = true;
                }
            }
            if release {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
