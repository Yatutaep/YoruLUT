use crate::config::Config;
use crate::lut::Lut3D;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D,
    ID3D11Texture3D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_MAP_WRITE_DISCARD, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE3D_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory2, IDXGIOutput1,
    IDXGIOutputDuplication, IDXGIResource, IDXGISwapChain1, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW, GetWindow,
    GetWindowDisplayAffinity, GetWindowThreadProcessId, IsWindowVisible, PeekMessageW,
    PostMessageW, RegisterClassW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, GW_HWNDPREV,
    HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Interface, PCSTR, PCWSTR};

pub const WM_OVERLAY_SHOWN: u32 = WM_APP + 60;
pub const WM_SCREENSHOT_SAVED: u32 = WM_APP + 61;
const OVERLAY_CLASS: &str = "YoruLutOverlayWindow";

#[repr(C)]
#[derive(Clone, Copy)]
struct ShaderConstants {
    resolution: [f32; 2],
    bloom_dir: [f32; 2],
    lut_size: f32,
    lut_intensity: f32,
    bloom_strength: f32,
    chromatic_aberration: f32,
    scanlines: f32,
    grain: f32,
    vignette: f32,
    contrast: f32,
    vibrance: f32,
    time_sec: f32,
    split_preview: f32,
    split_pos: f32,
    shadow_hue: f32,
    shadow_amt: f32,
    high_hue: f32,
    high_amt: f32,
    temperature: f32,
    tint: f32,
    hue_shift: f32,
    black_lift: f32,
    exposure: f32,
    gamma: f32,
    bloom_threshold: f32,
    sharpness: f32,
    dither: f32,
    protect_center: f32,
    hdr_scrgb: f32,
    _pad1: f32,
}

#[derive(Clone)]
pub struct ScreenshotRequest {
    pub split_override: Option<bool>,
    pub target_point: POINT,
    pub out_path: PathBuf,
    pub created: Instant,
}

#[derive(Clone)]
pub struct ShaderShared {
    pub cfg: Config,
    pub cfg_revision: u64,
    pub active_lut: Lut3D,
    pub lut_revision: u64,
    pub last_error: Option<String>,
    pub fallback_matrix: bool,
    pub active_monitors: usize,
    pub screenshot_req: Option<ScreenshotRequest>,
    pub screenshot_result: Option<Result<String, String>>,
}

pub struct ShaderController {
    shared: Arc<Mutex<ShaderShared>>,
    stop_flag: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl ShaderController {
    pub fn start(coord_hwnd: HWND, cfg: Config, initial_lut: Lut3D) -> Self {
        let shared = Arc::new(Mutex::new(ShaderShared {
            cfg,
            cfg_revision: 1,
            active_lut: initial_lut,
            lut_revision: 1,
            last_error: None,
            fallback_matrix: false,
            active_monitors: 0,
            screenshot_req: None,
            screenshot_result: None,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let shared_bg = Arc::clone(&shared);
        let stop_bg = Arc::clone(&stop_flag);
        let alive_bg = Arc::clone(&alive);
        let coord_raw = coord_hwnd.0 as isize;

        let worker = thread::spawn(move || {
            run_shader_supervisor(coord_raw, shared_bg, stop_bg);
            alive_bg.store(false, Ordering::SeqCst);
        });

        Self {
            shared,
            stop_flag,
            alive,
            worker: Some(worker),
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn active_monitor_count(&self) -> usize {
        self.shared
            .lock()
            .map(|g| g.active_monitors)
            .unwrap_or(1)
            .max(1)
    }

    pub fn update_config(&self, cfg: &Config) {
        if let Ok(mut g) = self.shared.lock() {
            g.cfg = cfg.clone();
            g.cfg_revision = g.cfg_revision.saturating_add(1);
        }
    }

    pub fn set_lut(&self, lut: Lut3D) {
        if let Ok(mut g) = self.shared.lock() {
            g.active_lut = lut;
            g.lut_revision = g.lut_revision.saturating_add(1);
            g.cfg_revision = g.cfg_revision.saturating_add(1);
        }
    }

    pub fn request_screenshot(
        &self,
        split_override: Option<bool>,
        target_point: POINT,
        out_path: PathBuf,
    ) {
        if let Ok(mut g) = self.shared.lock() {
            g.screenshot_req = Some(ScreenshotRequest {
                split_override,
                target_point,
                out_path,
                created: Instant::now(),
            });
            g.cfg_revision = g.cfg_revision.saturating_add(1);
        }
    }

    pub fn take_screenshot_result(&self) -> Option<Result<String, String>> {
        self.shared
            .lock()
            .ok()
            .and_then(|mut g| g.screenshot_result.take())
    }

    pub fn needs_matrix_fallback(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|g| {
            if g.fallback_matrix {
                Some(
                    g.last_error
                        .clone()
                        .unwrap_or_else(|| "Desktop duplication unavailable".to_string()),
                )
            } else {
                None
            }
        })
    }
}

impl Drop for ShaderController {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct GpuPipeline {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    _dcomp_dev: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    swap_rtv: ID3D11RenderTargetView,
    duplication: Option<IDXGIOutputDuplication>,
    output1: IDXGIOutput1,
    desktop_copy: ID3D11Texture2D,
    desktop_srv: ID3D11ShaderResourceView,
    desktop_format: DXGI_FORMAT,
    _bloom_tex_a: ID3D11Texture2D,
    bloom_rtv_a: ID3D11RenderTargetView,
    bloom_srv_a: ID3D11ShaderResourceView,
    _bloom_tex_b: ID3D11Texture2D,
    bloom_rtv_b: ID3D11RenderTargetView,
    bloom_srv_b: ID3D11ShaderResourceView,
    lut_srv: ID3D11ShaderResourceView,
    sampler_linear: ID3D11SamplerState,
    cbuffer: ID3D11Buffer,
    vs: ID3D11VertexShader,
    ps_bloom_extract: ID3D11PixelShader,
    ps_bloom_blur: ID3D11PixelShader,
    ps_composite: ID3D11PixelShader,
    device_name: String,
    mon_x: i32,
    mon_y: i32,
    width: u32,
    height: u32,
    bloom_divisor: u32,
    lut_size: u32,
    uploaded_lut_rev: u64,
    has_captured_frame: bool,
}

enum PollResult {
    Frame(bool),
    Timeout,
    Lost,
    NeedsRebuild,
}

fn verify_capture_exclusion(hwnd: HWND) -> bool {
    unsafe {
        if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
            return false;
        }
        let mut aff = 0u32;
        GetWindowDisplayAffinity(hwnd, &mut aff).is_ok() && aff == WDA_EXCLUDEFROMCAPTURE.0
    }
}

fn is_input_desktop_accessible() -> bool {
    type OpenInputDesktopFn = unsafe extern "system" fn(u32, i32, u32) -> *mut c_void;
    type CloseDesktopFn = unsafe extern "system" fn(*mut c_void) -> i32;
    unsafe {
        let u32_w = to_wide("user32.dll");
        let Ok(hmod) = GetModuleHandleW(PCWSTR(u32_w.as_ptr())) else {
            return true;
        };
        let Some(p_open) = GetProcAddress(hmod, PCSTR(b"OpenInputDesktop\0".as_ptr())) else {
            return true;
        };
        let Some(p_close) = GetProcAddress(hmod, PCSTR(b"CloseDesktop\0".as_ptr())) else {
            return true;
        };
        let open_fn: OpenInputDesktopFn = std::mem::transmute(p_open);
        let close_fn: CloseDesktopFn = std::mem::transmute(p_close);
        let hdesk = open_fn(0, 0, 0x0001);
        if hdesk.is_null() {
            false
        } else {
            let _ = close_fn(hdesk);
            true
        }
    }
}

fn is_shell_tray_class(cls: &str) -> bool {
    matches!(
        cls,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

fn has_shell_above_overlay(overlay_hwnd: HWND, self_pid: u32) -> bool {
    unsafe {
        let mut cur = overlay_hwnd;
        let mut class_buf = [0u16; 128];
        for _ in 0..48 {
            let Ok(prev) = GetWindow(cur, GW_HWNDPREV) else {
                break;
            };
            if prev.0.is_null() {
                break;
            }
            cur = prev;
            if !IsWindowVisible(prev).as_bool() {
                continue;
            }
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(prev, Some(&mut pid));
            if pid == self_pid {
                continue;
            }
            let len = GetClassNameW(prev, &mut class_buf);
            if len > 0 {
                let cls = String::from_utf16_lossy(&class_buf[..len as usize]);
                if is_shell_tray_class(&cls) {
                    return true;
                }
            }
        }
        false
    }
}

fn raise_above_shell_if_needed(
    overlay_hwnd: HWND,
    coord_hwnd: HWND,
    z_backoff_until: &mut Instant,
) {
    let now = Instant::now();
    if now < *z_backoff_until {
        return;
    }
    let self_pid = unsafe { GetCurrentProcessId() };
    if !has_shell_above_overlay(overlay_hwnd, self_pid) {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            overlay_hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = PostMessageW(Some(coord_hwnd), WM_OVERLAY_SHOWN, WPARAM(0), LPARAM(0));
    }
    // If OS keeps a XAML tray window in a higher UI band, avoid ping-ponging SetWindowPos.
    if has_shell_above_overlay(overlay_hwnd, self_pid) {
        *z_backoff_until = now + Duration::from_secs(2);
    }
}

#[derive(Clone, PartialEq, Eq)]
struct MonitorKey {
    device_name: String,
    mon_x: i32,
    mon_y: i32,
    mon_w: u32,
    mon_h: u32,
    is_primary: bool,
}

struct DxgiOutputInfo {
    key: MonitorKey,
    output1: IDXGIOutput1,
    adapter: IDXGIAdapter1,
}

struct RunningMonitorWorker {
    key: MonitorKey,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RunningMonitorWorker {
    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn build_overlay_and_pipeline(
    target_device: Option<&str>,
    lut: &Lut3D,
    lut_rev: u64,
) -> Result<(HWND, GpuPipeline, MonitorKey), String> {
    let info = find_dxgi_output(target_device)?;
    let hwnd = create_excluded_overlay_window(
        info.key.mon_x,
        info.key.mon_y,
        info.key.mon_w,
        info.key.mon_h,
    )?;
    match GpuPipeline::new(
        hwnd,
        &info.adapter,
        &info.output1,
        info.key.device_name.clone(),
        info.key.mon_x,
        info.key.mon_y,
        info.key.mon_w,
        info.key.mon_h,
        lut,
        lut_rev,
    ) {
        Ok(gpu) => Ok((hwnd, gpu, info.key)),
        Err(err) => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            Err(err)
        }
    }
}

fn claim_screenshot_if_mine(
    shared: &Arc<Mutex<ShaderShared>>,
    mon_x: i32,
    mon_y: i32,
    width: u32,
    height: u32,
    is_primary: bool,
) -> Option<ScreenshotRequest> {
    let mut g = shared.lock().ok()?;
    let req = g.screenshot_req.as_ref()?;
    let pt = req.target_point;
    let in_bounds = pt.x >= mon_x
        && pt.x < mon_x + (width as i32)
        && pt.y >= mon_y
        && pt.y < mon_y + (height as i32);
    if in_bounds || (is_primary && req.created.elapsed() >= Duration::from_millis(250)) {
        g.screenshot_req.take()
    } else {
        None
    }
}

fn post_screenshot_error(coord_raw: isize, shared: &Arc<Mutex<ShaderShared>>, err: String) {
    if let Ok(mut g) = shared.lock() {
        g.screenshot_result = Some(Err(err));
    }
    unsafe {
        let coord = HWND(coord_raw as *mut c_void);
        let _ = PostMessageW(Some(coord), WM_SCREENSHOT_SAVED, WPARAM(0), LPARAM(0));
    }
}

fn fulfill_screenshot_if_claimed(
    coord_raw: isize,
    shared: &Arc<Mutex<ShaderShared>>,
    gpu: &GpuPipeline,
    cfg: &Config,
    is_primary: bool,
    elapsed_s: f32,
) {
    let Some(req) = claim_screenshot_if_mine(
        shared,
        gpu.mon_x,
        gpu.mon_y,
        gpu.width,
        gpu.height,
        is_primary,
    ) else {
        return;
    };
    let mut shot_cfg = cfg.clone();
    shot_cfg.enabled = true;
    if let Some(sp) = req.split_override {
        shot_cfg.split_preview = sp;
    }
    match gpu.capture_screenshot_rgb(&shot_cfg, elapsed_s) {
        Ok(rgb) => {
            let shared_bg = Arc::clone(shared);
            let w = gpu.width;
            let h = gpu.height;
            thread::spawn(move || {
                let res = crate::png::write_rgb_png(&req.out_path, w, h, &rgb).map(|_| {
                    req.out_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("screenshot.png")
                        .to_string()
                });
                if let Ok(mut g) = shared_bg.lock() {
                    g.screenshot_result = Some(res);
                }
                unsafe {
                    let coord = HWND(coord_raw as *mut c_void);
                    let _ = PostMessageW(Some(coord), WM_SCREENSHOT_SAVED, WPARAM(0), LPARAM(0));
                }
            });
        }
        Err(err) => post_screenshot_error(coord_raw, shared, err),
    }
}

fn run_shader_supervisor(coord_raw: isize, shared: Arc<Mutex<ShaderShared>>, stop: Arc<AtomicBool>) {
    let mut workers: Vec<RunningMonitorWorker> = Vec::new();
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let mut last_all_monitors: Option<bool> = None;
    let mut empty_failures: u32 = 0;

    while !stop.load(Ordering::Relaxed) {
        let all_monitors = shared
            .lock()
            .map(|g| g.cfg.all_monitors)
            .unwrap_or(true);

        if last_all_monitors != Some(all_monitors) || last_scan.elapsed() >= Duration::from_millis(750)
        {
            last_all_monitors = Some(all_monitors);
            last_scan = Instant::now();

            match enum_dxgi_outputs(all_monitors) {
                Ok(targets) => {
                    empty_failures = 0;
                    let mut i = 0;
                    while i < workers.len() {
                        let still_present = targets.iter().any(|t| t.key == workers[i].key);
                        if !still_present {
                            let mut w = workers.remove(i);
                            w.shutdown();
                        } else {
                            i += 1;
                        }
                    }
                    for t in targets {
                        if !workers.iter().any(|w| w.key == t.key) {
                            let w_stop = Arc::new(AtomicBool::new(false));
                            let w_stop_bg = Arc::clone(&w_stop);
                            let shared_bg = Arc::clone(&shared);
                            let key_clone = t.key.clone();
                            let handle = thread::spawn(move || {
                                run_monitor_worker(coord_raw, shared_bg, w_stop_bg, key_clone);
                            });
                            workers.push(RunningMonitorWorker {
                                key: t.key,
                                stop: w_stop,
                                handle: Some(handle),
                            });
                        }
                    }
                    if let Ok(mut g) = shared.lock() {
                        g.active_monitors = workers.len();
                    }
                }
                Err(err) => {
                    empty_failures += 1;
                    if empty_failures >= 15 && workers.is_empty() {
                        if let Ok(mut g) = shared.lock() {
                            g.last_error = Some(err);
                            g.fallback_matrix = true;
                        }
                        break;
                    }
                }
            }
        }

        let mut idx = 0;
        while idx < workers.len() {
            let finished = workers[idx]
                .handle
                .as_ref()
                .map(|h| h.is_finished())
                .unwrap_or(true);
            if finished {
                let mut w = workers.remove(idx);
                w.shutdown();
            } else {
                idx += 1;
            }
        }

        if let Ok(g) = shared.lock() {
            if g.fallback_matrix {
                break;
            }
        }

        thread::sleep(Duration::from_millis(80));
    }

    for mut w in workers {
        w.shutdown();
    }
}

fn run_monitor_worker(
    coord_raw: isize,
    shared: Arc<Mutex<ShaderShared>>,
    stop: Arc<AtomicBool>,
    mon_key: MonitorKey,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let coord_hwnd = HWND(coord_raw as *mut c_void);

        let initial_lut = {
            shared
                .lock()
                .map(|g| (g.active_lut.clone(), g.lut_revision))
                .unwrap_or_else(|_| (crate::lut::generate_builtin_lut("cyberpunk_edgerunners"), 1))
        };

        let (mut overlay_hwnd, mut gpu_opt): (Option<HWND>, Option<GpuPipeline>) =
            match build_overlay_and_pipeline(Some(&mon_key.device_name), &initial_lut.0, initial_lut.1)
            {
                Ok((hwnd, p, _)) => (Some(hwnd), Some(p)),
                Err(err) => {
                    if mon_key.is_primary {
                        if let Ok(mut g) = shared.lock() {
                            g.last_error = Some(err);
                            g.fallback_matrix = true;
                        }
                    }
                    CoUninitialize();
                    return;
                }
            };

        let mut overlay_visible = false;
        let start_time = Instant::now();
        let mut last_present = Instant::now() - Duration::from_secs(1);
        let mut last_reacquire = Instant::now() - Duration::from_secs(1);
        let mut last_z_check = Instant::now() - Duration::from_secs(1);
        let mut z_backoff_until = Instant::now();
        let mut desktop_blocked_since: Option<Instant> = None;
        let mut duplication_lost = false;
        let mut needs_rebuild = false;
        let mut reacquire_failures: u32 = 0;
        let mut rebuild_failures: u32 = 0;
        let mut last_cfg_rev: u64 = 0;
        let mut pending_dirty = true;

        while !stop.load(Ordering::Relaxed) {
            if let Some(hwnd) = overlay_hwnd {
                pump_window_messages(hwnd);
            }

            let cur_uploaded_rev = gpu_opt.as_ref().map(|g| g.uploaded_lut_rev).unwrap_or(0);
            let (cfg, cfg_rev, active_lut, lut_rev, new_lut) = {
                if let Ok(g) = shared.lock() {
                    let lut = if g.lut_revision != cur_uploaded_rev {
                        Some(g.active_lut.clone())
                    } else {
                        None
                    };
                    (
                        g.cfg.clone(),
                        g.cfg_revision,
                        g.active_lut.clone(),
                        g.lut_revision,
                        lut,
                    )
                } else {
                    break;
                }
            };

            if cfg_rev != last_cfg_rev {
                last_cfg_rev = cfg_rev;
                pending_dirty = true;
            }

            let should_be_active = cfg.enabled && cfg.engine == "shader";

            if !should_be_active {
                if overlay_visible {
                    if let Some(hwnd) = overlay_hwnd {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    overlay_visible = false;
                }
                if let Some(gpu) = gpu_opt.as_mut() {
                    let has_req = shared
                        .lock()
                        .map(|g| g.screenshot_req.is_some())
                        .unwrap_or(false);
                    if has_req {
                        if let Some(lut) = new_lut {
                            let _ = gpu.upload_lut(&lut, lut_rev);
                        }
                        if !gpu.has_captured_frame {
                            let _ = gpu.poll_desktop_frame(40);
                        }
                        if gpu.has_captured_frame {
                            fulfill_screenshot_if_claimed(
                                coord_raw,
                                &shared,
                                gpu,
                                &cfg,
                                mon_key.is_primary,
                                start_time.elapsed().as_secs_f32(),
                            );
                        } else if mon_key.is_primary {
                            if let Some(_req) = claim_screenshot_if_mine(
                                &shared,
                                gpu.mon_x,
                                gpu.mon_y,
                                gpu.width,
                                gpu.height,
                                true,
                            ) {
                                post_screenshot_error(coord_raw, &shared, "no_frame".to_string());
                            }
                        }
                    }
                    gpu.has_captured_frame = false;
                }
                thread::sleep(Duration::from_millis(50));
                continue;
            }

            if needs_rebuild || gpu_opt.is_none() {
                if overlay_visible {
                    if let Some(hwnd) = overlay_hwnd {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    overlay_visible = false;
                }
                gpu_opt = None;
                if let Some(hwnd) = overlay_hwnd.take() {
                    let _ = DestroyWindow(hwnd);
                }

                let desktop_ok = is_input_desktop_accessible();
                if !desktop_ok {
                    let blocked = desktop_blocked_since.get_or_insert_with(Instant::now);
                    if blocked.elapsed() < Duration::from_secs(2) {
                        thread::sleep(Duration::from_millis(120));
                        continue;
                    }
                    desktop_blocked_since = Some(Instant::now());
                } else {
                    desktop_blocked_since = None;
                }

                if last_reacquire.elapsed() < Duration::from_millis(350) {
                    thread::sleep(Duration::from_millis(40));
                    continue;
                }
                last_reacquire = Instant::now();

                match build_overlay_and_pipeline(Some(&mon_key.device_name), &active_lut, lut_rev)
                {
                    Ok((hwnd, p, _)) => {
                        overlay_hwnd = Some(hwnd);
                        gpu_opt = Some(p);
                        needs_rebuild = false;
                        duplication_lost = false;
                        reacquire_failures = 0;
                        rebuild_failures = 0;
                        pending_dirty = true;
                    }
                    Err(err) => {
                        rebuild_failures += 1;
                        if desktop_ok && rebuild_failures >= 15 {
                            if mon_key.is_primary {
                                if let Ok(mut g) = shared.lock() {
                                    g.last_error = Some(err);
                                    g.fallback_matrix = true;
                                }
                            }
                            break;
                        }
                        thread::sleep(Duration::from_millis(80));
                    }
                }
                continue;
            }

            let hwnd = overlay_hwnd.unwrap();
            let gpu = gpu_opt.as_mut().unwrap();

            if let Some(lut) = new_lut {
                let _ = gpu.upload_lut(&lut, lut_rev);
                pending_dirty = true;
            }
            let desired_div = cfg.bloom_divisor();
            if desired_div != gpu.bloom_divisor {
                let _ = gpu.resize_bloom_targets(desired_div);
                pending_dirty = true;
            }

            if gpu.device.GetDeviceRemovedReason().is_err() {
                if overlay_visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    overlay_visible = false;
                }
                needs_rebuild = true;
                last_reacquire = Instant::now();
                continue;
            }

            if duplication_lost {
                if overlay_visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    overlay_visible = false;
                }
                gpu.drop_duplication();

                let desktop_ok = is_input_desktop_accessible();
                if !desktop_ok {
                    let blocked = desktop_blocked_since.get_or_insert_with(Instant::now);
                    if blocked.elapsed() < Duration::from_secs(2) {
                        thread::sleep(Duration::from_millis(120));
                        continue;
                    }
                    desktop_blocked_since = Some(Instant::now());
                } else {
                    desktop_blocked_since = None;
                }

                if last_reacquire.elapsed() >= Duration::from_millis(300) {
                    last_reacquire = Instant::now();
                    if gpu.recreate_duplication().is_ok() {
                        duplication_lost = false;
                        reacquire_failures = 0;
                        pending_dirty = true;
                    } else {
                        reacquire_failures += 1;
                        if reacquire_failures >= 2 {
                            needs_rebuild = true;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(40));
                continue;
            }

            if overlay_visible && last_z_check.elapsed() >= Duration::from_millis(250) {
                last_z_check = Instant::now();
                raise_above_shell_if_needed(hwnd, coord_hwnd, &mut z_backoff_until);
            }

            let animated = cfg.grade.grain > 0.005 || cfg.grade.scanlines > 0.005;
            let frame_interval = if cfg.fps_cap > 0 {
                Duration::from_secs_f64(1.0 / (cfg.fps_cap as f64))
            } else {
                Duration::from_millis(7)
            };

            let since_present = last_present.elapsed();
            if !pending_dirty && since_present < frame_interval {
                if gpu.has_captured_frame {
                    fulfill_screenshot_if_claimed(
                        coord_raw,
                        &shared,
                        gpu,
                        &cfg,
                        mon_key.is_primary,
                        start_time.elapsed().as_secs_f32(),
                    );
                }
                let wait = (frame_interval - since_present).min(Duration::from_millis(16));
                thread::sleep(wait);
                continue;
            }

            let timeout_ms = if animated { 8 } else { 33 };
            let mut got_new_desktop_frame = false;

            match gpu.poll_desktop_frame(timeout_ms) {
                PollResult::Frame(updated) => {
                    got_new_desktop_frame = updated;
                }
                PollResult::Timeout => {}
                PollResult::NeedsRebuild => {
                    if overlay_visible {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        overlay_visible = false;
                    }
                    needs_rebuild = true;
                    last_reacquire = Instant::now() - Duration::from_millis(350);
                    continue;
                }
                PollResult::Lost => {
                    if overlay_visible {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        overlay_visible = false;
                    }
                    duplication_lost = true;
                    reacquire_failures = 0;
                    last_reacquire = Instant::now();
                    thread::sleep(Duration::from_millis(50));
                    continue;
                }
            }

            let need_render = gpu.has_captured_frame
                && (got_new_desktop_frame
                    || pending_dirty
                    || (animated && last_present.elapsed() >= frame_interval));

            if need_render {
                let elapsed_s = start_time.elapsed().as_secs_f32();
                if gpu.render_frame(&cfg, elapsed_s).is_ok() {
                    last_present = Instant::now();
                    pending_dirty = false;

                    if !overlay_visible {
                        if !verify_capture_exclusion(hwnd) {
                            let _ = ShowWindow(hwnd, SW_HIDE);
                            needs_rebuild = true;
                            last_reacquire = Instant::now();
                            continue;
                        }
                        let _ = SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            gpu.mon_x,
                            gpu.mon_y,
                            gpu.width as i32,
                            gpu.height as i32,
                            SWP_NOACTIVATE,
                        );
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        overlay_visible = true;
                        let _ =
                            PostMessageW(Some(coord_hwnd), WM_OVERLAY_SHOWN, WPARAM(0), LPARAM(0));
                    }
                } else {
                    if overlay_visible {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        overlay_visible = false;
                    }
                    gpu.drop_duplication();
                    duplication_lost = true;
                    reacquire_failures = 0;
                    last_reacquire = Instant::now();
                }
            } else if !got_new_desktop_frame {
                thread::sleep(Duration::from_millis(6));
            }

            if gpu.has_captured_frame {
                fulfill_screenshot_if_claimed(
                    coord_raw,
                    &shared,
                    gpu,
                    &cfg,
                    mon_key.is_primary,
                    start_time.elapsed().as_secs_f32(),
                );
            }
        }

        if let Some(hwnd) = overlay_hwnd {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = DestroyWindow(hwnd);
        }
        CoUninitialize();
    }
}

fn pump_window_messages(hwnd: HWND) {
    unsafe {
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn enum_dxgi_outputs(all_monitors: bool) -> Result<Vec<DxgiOutputInfo>, String> {
    unsafe {
        let factory: IDXGIFactory1 =
            CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
        let primary_hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut all = Vec::new();

        let mut a_idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(a_idx) {
            let mut o_idx = 0u32;
            while let Ok(output) = adapter.EnumOutputs(o_idx) {
                if let Ok(desc) = output.GetDesc() {
                    if desc.AttachedToDesktop.as_bool() {
                        if let Ok(out1) = output.cast::<IDXGIOutput1>() {
                            let r = desc.DesktopCoordinates;
                            let w = (r.right - r.left).max(1) as u32;
                            let h = (r.bottom - r.top).max(1) as u32;
                            let dev_name = String::from_utf16_lossy(&desc.DeviceName)
                                .trim_end_matches('\0')
                                .to_string();
                            all.push(DxgiOutputInfo {
                                key: MonitorKey {
                                    device_name: dev_name,
                                    mon_x: r.left,
                                    mon_y: r.top,
                                    mon_w: w,
                                    mon_h: h,
                                    is_primary: desc.Monitor == primary_hmon,
                                },
                                output1: out1,
                                adapter: adapter.clone(),
                            });
                        }
                    }
                }
                o_idx += 1;
            }
            a_idx += 1;
        }

        if all.is_empty() {
            return Err("No active DXGI display output found".to_string());
        }
        if !all.iter().any(|o| o.key.is_primary) {
            all[0].key.is_primary = true;
        }
        if !all_monitors {
            all.retain(|o| o.key.is_primary);
        }
        Ok(all)
    }
}

fn find_dxgi_output(target_device: Option<&str>) -> Result<DxgiOutputInfo, String> {
    let mut outputs = enum_dxgi_outputs(true)?;
    if let Some(name) = target_device {
        if let Some(pos) = outputs.iter().position(|o| o.key.device_name == name) {
            return Ok(outputs.swap_remove(pos));
        }
    }
    if let Some(pos) = outputs.iter().position(|o| o.key.is_primary) {
        return Ok(outputs.swap_remove(pos));
    }
    Ok(outputs.swap_remove(0))
}

fn create_excluded_overlay_window(
    mon_x: i32,
    mon_y: i32,
    mon_w: u32,
    mon_h: u32,
) -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_w = to_wide(OVERLAY_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..zeroed()
        };
        let _ = RegisterClassW(&wc);

        // Pure DirectComposition window (no WS_EX_LAYERED / redirection bitmap) so DWM
        // backdrop/acrylic surfaces don't conflict with legacy layered window redirection.
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            mon_x,
            mon_y,
            mon_w as i32,
            mon_h as i32,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW overlay: {e}"))?;

        // CRITICAL: Exclude this overlay from Desktop Duplication to avoid feedback loops!
        if let Err(e) = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) {
            let _ = DestroyWindow(hwnd);
            return Err(format!("SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) failed: {e}"));
        }

        Ok(hwnd)
    }
}

impl GpuPipeline {
    fn new(
        hwnd: HWND,
        adapter: &IDXGIAdapter1,
        output1: &IDXGIOutput1,
        device_name: String,
        mon_x: i32,
        mon_y: i32,
        width: u32,
        height: u32,
        initial_lut: &Lut3D,
        lut_rev: u64,
    ) -> Result<Self, String> {
        unsafe {
            let mut dev_opt: Option<ID3D11Device> = None;
            let mut ctx_opt: Option<ID3D11DeviceContext> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];

            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev_opt),
                None,
                Some(&mut ctx_opt),
            )
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;

            let device = dev_opt.ok_or("Missing D3D11Device")?;
            let ctx = ctx_opt.ok_or("Missing D3D11DeviceContext")?;
            let dxgi_dev: IDXGIDevice = device
                .cast()
                .map_err(|e| format!("IDXGIDevice cast: {e}"))?;
            let dxgi_factory: IDXGIFactory2 = adapter
                .GetParent()
                .map_err(|e| format!("GetParent IDXGIFactory2: {e}"))?;

            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };

            let swap_chain = dxgi_factory
                .CreateSwapChainForComposition(&device, &swap_desc, None)
                .map_err(|e| format!("CreateSwapChainForComposition: {e}"))?;

            let backbuf: ID3D11Texture2D = swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("SwapChain GetBuffer: {e}"))?;
            let mut rtv_opt = None;
            device
                .CreateRenderTargetView(&backbuf, None, Some(&mut rtv_opt))
                .map_err(|e| format!("CreateRenderTargetView: {e}"))?;
            let swap_rtv = rtv_opt.ok_or("Missing swap_rtv")?;

            let dcomp_dev: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)
                .map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
            let dcomp_target = dcomp_dev
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd: {e}"))?;
            let dcomp_visual = dcomp_dev
                .CreateVisual()
                .map_err(|e| format!("CreateVisual: {e}"))?;
            dcomp_visual
                .SetContent(&swap_chain)
                .map_err(|e| format!("SetContent: {e}"))?;
            dcomp_target
                .SetRoot(&dcomp_visual)
                .map_err(|e| format!("SetRoot: {e}"))?;
            dcomp_dev
                .Commit()
                .map_err(|e| format!("DComposition Commit: {e}"))?;

            let duplication = output1
                .DuplicateOutput(&device)
                .map_err(|e| format!("DuplicateOutput: {e}"))?;

            let desktop_format = DXGI_FORMAT_B8G8R8A8_UNORM;
            let (desktop_copy, desktop_srv) =
                create_desktop_copy_tex(&device, width, height, desktop_format)?;

            let bw = (width / 4).max(64);
            let bh = (height / 4).max(64);
            let (bloom_tex_a, bloom_rtv_a, bloom_srv_a) = create_bloom_rt(&device, bw, bh)?;
            let (bloom_tex_b, bloom_rtv_b, bloom_srv_b) = create_bloom_rt(&device, bw, bh)?;

            let (_, lut_srv) = create_lut_texture(&device, initial_lut)?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..zeroed()
            };
            let mut samp_opt = None;
            device
                .CreateSamplerState(&samp_desc, Some(&mut samp_opt))
                .map_err(|e| format!("CreateSamplerState: {e}"))?;
            let sampler_linear = samp_opt.ok_or("Missing sampler")?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<ShaderConstants>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..zeroed()
            };
            let mut cb_opt = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cb_opt))
                .map_err(|e| format!("CreateBuffer CB: {e}"))?;
            let cbuffer = cb_opt.ok_or("Missing cbuffer")?;

            let vs_blob = compile_hlsl(HLSL_SOURCE, "vs_main", "vs_5_0")?;
            let mut vs_opt = None;
            device
                .CreateVertexShader(
                    std::slice::from_raw_parts(
                        vs_blob.GetBufferPointer() as *const u8,
                        vs_blob.GetBufferSize(),
                    ),
                    None,
                    Some(&mut vs_opt),
                )
                .map_err(|e| format!("CreateVertexShader: {e}"))?;
            let vs = vs_opt.ok_or("Missing VS")?;

            let ps_bloom_extract = compile_ps(&device, "ps_bloom_extract")?;
            let ps_bloom_blur = compile_ps(&device, "ps_bloom_blur")?;
            let ps_composite = compile_ps(&device, "ps_composite")?;

            Ok(Self {
                device,
                ctx,
                _dcomp_dev: dcomp_dev,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                swap_rtv,
                duplication: Some(duplication),
                output1: output1.clone(),
                desktop_copy,
                desktop_srv,
                desktop_format,
                _bloom_tex_a: bloom_tex_a,
                bloom_rtv_a,
                bloom_srv_a,
                _bloom_tex_b: bloom_tex_b,
                bloom_rtv_b,
                bloom_srv_b,
                lut_srv,
                sampler_linear,
                cbuffer,
                vs,
                ps_bloom_extract,
                ps_bloom_blur,
                ps_composite,
                device_name,
                mon_x,
                mon_y,
                width,
                height,
                bloom_divisor: 4,
                lut_size: initial_lut.size as u32,
                uploaded_lut_rev: lut_rev,
                has_captured_frame: false,
            })
        }
    }

    fn resize_bloom_targets(&mut self, divisor: u32) -> Result<(), String> {
        let bw = (self.width / divisor.max(2)).max(64);
        let bh = (self.height / divisor.max(2)).max(64);
        let (ta, ra, sa) = create_bloom_rt(&self.device, bw, bh)?;
        let (tb, rb, sb) = create_bloom_rt(&self.device, bw, bh)?;
        self._bloom_tex_a = ta;
        self.bloom_rtv_a = ra;
        self.bloom_srv_a = sa;
        self._bloom_tex_b = tb;
        self.bloom_rtv_b = rb;
        self.bloom_srv_b = sb;
        self.bloom_divisor = divisor;
        Ok(())
    }

    fn upload_lut(&mut self, lut: &Lut3D, rev: u64) -> Result<(), String> {
        let (_, srv) = create_lut_texture(&self.device, lut)?;
        self.lut_srv = srv;
        self.lut_size = lut.size as u32;
        self.uploaded_lut_rev = rev;
        Ok(())
    }

    fn drop_duplication(&mut self) {
        self.duplication = None;
        self.has_captured_frame = false;
    }

    fn recreate_duplication(&mut self) -> Result<(), String> {
        // CRITICAL: Must release old IDXGIOutputDuplication BEFORE calling DuplicateOutput,
        // otherwise DXGI rejects creation with DXGI_ERROR_NOT_CURRENTLY_AVAILABLE.
        self.duplication = None;
        self.has_captured_frame = false;
        unsafe {
            if let Ok(dup) = self.output1.DuplicateOutput(&self.device) {
                self.duplication = Some(dup);
                return Ok(());
            }
            let fresh = find_dxgi_output(Some(&self.device_name))?;
            if fresh.key.mon_w != self.width || fresh.key.mon_h != self.height {
                return Err("display_resized".to_string());
            }
            self.output1 = fresh.output1;
            let dup = self
                .output1
                .DuplicateOutput(&self.device)
                .map_err(|e| format!("DuplicateOutput recreate: {e}"))?;
            self.duplication = Some(dup);
            Ok(())
        }
    }

    fn poll_desktop_frame(&mut self, timeout_ms: u32) -> PollResult {
        unsafe {
            let Some(dup) = self.duplication.clone() else {
                return PollResult::Lost;
            };
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res_opt: Option<IDXGIResource> = None;
            if let Err(e) = dup.AcquireNextFrame(timeout_ms, &mut info, &mut res_opt) {
                if e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                    return PollResult::Timeout;
                }
                self.drop_duplication();
                return PollResult::Lost;
            }

            let updated = info.LastPresentTime != 0
                || info.AccumulatedFrames > 0
                || (!self.has_captured_frame && info.LastMouseUpdateTime == 0);
            if updated {
                if let Some(res) = res_opt {
                    if let Ok(tex) = res.cast::<ID3D11Texture2D>() {
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        tex.GetDesc(&mut desc);
                        if desc.Width != self.width || desc.Height != self.height {
                            let _ = dup.ReleaseFrame();
                            self.drop_duplication();
                            return PollResult::NeedsRebuild;
                        }
                        if desc.Format != self.desktop_format {
                            if let Ok((copy_tex, copy_srv)) = create_desktop_copy_tex(
                                &self.device,
                                self.width,
                                self.height,
                                desc.Format,
                            ) {
                                self.desktop_copy = copy_tex;
                                self.desktop_srv = copy_srv;
                                self.desktop_format = desc.Format;
                            }
                        }
                        self.ctx.CopyResource(&self.desktop_copy, &tex);
                        self.has_captured_frame = true;
                    }
                }
            }
            if let Err(e) = dup.ReleaseFrame() {
                if e.code() != DXGI_ERROR_WAIT_TIMEOUT {
                    self.drop_duplication();
                    return PollResult::Lost;
                }
            }
            PollResult::Frame(updated)
        }
    }

    fn render_passes(&self, cfg: &Config, time_sec: f32, target_rtv: &ID3D11RenderTargetView) {
        unsafe {
            let div = self.bloom_divisor.max(2);
            let bw = ((self.width / div).max(64)) as f32;
            let bh = ((self.height / div).max(64)) as f32;
            let full_vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.width as f32,
                Height: self.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            let bloom_vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: bw,
                Height: bh,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };

            self.ctx
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.VSSetShader(&self.vs, None);
            let samplers = [Some(self.sampler_linear.clone())];
            self.ctx.PSSetSamplers(0, Some(&samplers));

            // Optional 3-step Neon Bloom when bloom > 0.01
            if cfg.grade.bloom > 0.01 {
                // Pass 1: Bright extract -> bloom_tex_a (with LUT bound so bloom matches LUT colors)
                self.update_cb(cfg, [1.0 / self.width as f32, 1.0 / self.height as f32], time_sec);
                self.ctx.RSSetViewports(Some(&[bloom_vp]));
                self.ctx
                    .OMSetRenderTargets(Some(&[Some(self.bloom_rtv_a.clone())]), None);
                self.ctx.PSSetShaderResources(
                    0,
                    Some(&[Some(self.desktop_srv.clone()), Some(self.lut_srv.clone())]),
                );
                self.ctx.PSSetShader(&self.ps_bloom_extract, None);
                self.ctx.Draw(3, 0);

                // Pass 2: Horizontal blur -> bloom_tex_b
                self.ctx.OMSetRenderTargets(None, None);
                self.update_cb(cfg, [1.5 / bw, 0.0], time_sec);
                self.ctx
                    .OMSetRenderTargets(Some(&[Some(self.bloom_rtv_b.clone())]), None);
                self.ctx
                    .PSSetShaderResources(0, Some(&[Some(self.bloom_srv_a.clone())]));
                self.ctx.PSSetShader(&self.ps_bloom_blur, None);
                self.ctx.Draw(3, 0);

                // Pass 3: Vertical blur -> bloom_tex_a
                self.ctx.OMSetRenderTargets(None, None);
                self.update_cb(cfg, [0.0, 1.5 / bh], time_sec);
                self.ctx
                    .OMSetRenderTargets(Some(&[Some(self.bloom_rtv_a.clone())]), None);
                self.ctx
                    .PSSetShaderResources(0, Some(&[Some(self.bloom_srv_b.clone())]));
                self.ctx.Draw(3, 0);

                // Ultra quality: second wide halation pass for velvety cinema glow
                if cfg.bloom_quality >= 2 {
                    self.ctx.OMSetRenderTargets(None, None);
                    self.update_cb(cfg, [2.6 / bw, 0.0], time_sec);
                    self.ctx
                        .OMSetRenderTargets(Some(&[Some(self.bloom_rtv_b.clone())]), None);
                    self.ctx
                        .PSSetShaderResources(0, Some(&[Some(self.bloom_srv_a.clone())]));
                    self.ctx.Draw(3, 0);

                    self.ctx.OMSetRenderTargets(None, None);
                    self.update_cb(cfg, [0.0, 2.6 / bh], time_sec);
                    self.ctx
                        .OMSetRenderTargets(Some(&[Some(self.bloom_rtv_a.clone())]), None);
                    self.ctx
                        .PSSetShaderResources(0, Some(&[Some(self.bloom_srv_b.clone())]));
                    self.ctx.Draw(3, 0);
                }
            }

            // Final Composite Pass -> target RTV
            self.ctx.OMSetRenderTargets(None, None);
            self.update_cb(cfg, [0.0, 0.0], time_sec);
            self.ctx.RSSetViewports(Some(&[full_vp]));
            self.ctx
                .OMSetRenderTargets(Some(&[Some(target_rtv.clone())]), None);
            let srvs = [
                Some(self.desktop_srv.clone()),
                Some(self.lut_srv.clone()),
                Some(self.bloom_srv_a.clone()),
            ];
            self.ctx.PSSetShaderResources(0, Some(&srvs));
            self.ctx.PSSetShader(&self.ps_composite, None);
            self.ctx.Draw(3, 0);

            self.ctx.PSSetShaderResources(0, Some(&[None, None, None]));
            self.ctx.OMSetRenderTargets(None, None);
        }
    }

    fn render_frame(&self, cfg: &Config, time_sec: f32) -> Result<(), String> {
        self.render_passes(cfg, time_sec, &self.swap_rtv);
        unsafe {
            self.swap_chain
                .Present(1, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                .ok()
                .map_err(|e| format!("Present: {e}"))?;
            Ok(())
        }
    }

    fn capture_screenshot_rgb(&self, cfg: &Config, time_sec: f32) -> Result<Vec<u8>, String> {
        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: self.width,
                Height: self.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..zeroed()
            };
            let mut rt_tex_opt = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex_opt))
                .map_err(|e| format!("CreateTexture2D shot rt: {e}"))?;
            let rt_tex = rt_tex_opt.ok_or("Missing shot rt_tex")?;

            let mut rtv_opt = None;
            self.device
                .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv_opt))
                .map_err(|e| format!("CreateRTV shot: {e}"))?;
            let shot_rtv = rtv_opt.ok_or("Missing shot rtv")?;

            let stg_desc = D3D11_TEXTURE2D_DESC {
                Width: self.width,
                Height: self.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..zeroed()
            };
            let mut stg_opt = None;
            self.device
                .CreateTexture2D(&stg_desc, None, Some(&mut stg_opt))
                .map_err(|e| format!("CreateTexture2D shot staging: {e}"))?;
            let staging = stg_opt.ok_or("Missing shot staging")?;

            self.render_passes(cfg, time_sec, &shot_rtv);
            self.ctx.CopyResource(&staging, &rt_tex);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map screenshot staging: {e}"))?;

            let w = self.width as usize;
            let h = self.height as usize;
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;
            let mut rgb = Vec::with_capacity(w * h * 3);
            for y in 0..h {
                let row = std::slice::from_raw_parts(base.add(y * pitch), w * 4);
                for px in row.chunks_exact(4) {
                    rgb.push(px[2]);
                    rgb.push(px[1]);
                    rgb.push(px[0]);
                }
            }
            self.ctx.Unmap(&staging, 0);
            Ok(rgb)
        }
    }

    fn update_cb(&self, cfg: &Config, bloom_dir: [f32; 2], time_sec: f32) {
        let g = &cfg.grade;
        let data = ShaderConstants {
            resolution: [self.width as f32, self.height as f32],
            bloom_dir,
            lut_size: self.lut_size as f32,
            lut_intensity: g.lut_intensity,
            bloom_strength: g.bloom,
            chromatic_aberration: g.chromatic_aberration,
            scanlines: g.scanlines,
            grain: g.grain,
            vignette: g.vignette,
            contrast: g.contrast,
            vibrance: g.vibrance,
            time_sec,
            split_preview: if cfg.split_preview { 1.0 } else { 0.0 },
            split_pos: cfg.split_pos,
            shadow_hue: g.shadow_hue,
            shadow_amt: g.shadow_amt,
            high_hue: g.high_hue,
            high_amt: g.high_amt,
            temperature: g.temperature,
            tint: g.tint,
            hue_shift: g.hue_shift,
            black_lift: g.black_lift,
            exposure: g.exposure,
            gamma: g.gamma,
            bloom_threshold: g.bloom_threshold,
            sharpness: g.sharpness,
            dither: g.dither,
            protect_center: if cfg.protect_center_text { 1.0 } else { 0.0 },
            hdr_scrgb: if self.desktop_format == DXGI_FORMAT_R16G16B16A16_FLOAT {
                1.0
            } else {
                0.0
            },
            _pad1: 0.0,
        };
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .ctx
                .Map(&self.cbuffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(&data, mapped.pData as *mut ShaderConstants, 1);
                self.ctx.Unmap(&self.cbuffer, 0);
            }
            let cbs = [Some(self.cbuffer.clone())];
            self.ctx.PSSetConstantBuffers(0, Some(&cbs));
        }
    }
}

fn create_desktop_copy_tex(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView), String> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..zeroed()
        };
        let mut tex_opt = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut tex_opt))
            .map_err(|e| format!("CreateTexture2D desktop_copy: {e}"))?;
        let tex = tex_opt.ok_or("Missing desktop_copy")?;
        let mut srv_opt = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv_opt))
            .map_err(|e| format!("CreateSRV desktop_copy: {e}"))?;
        let srv = srv_opt.ok_or("Missing desktop_srv")?;
        Ok((tex, srv))
    }
}

fn create_bloom_rt(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<
    (
        ID3D11Texture2D,
        ID3D11RenderTargetView,
        ID3D11ShaderResourceView,
    ),
    String,
> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..zeroed()
        };
        let mut tex_opt = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut tex_opt))
            .map_err(|e| format!("CreateTexture2D bloom: {e}"))?;
        let tex = tex_opt.ok_or("Missing bloom tex")?;
        let mut rtv_opt = None;
        device
            .CreateRenderTargetView(&tex, None, Some(&mut rtv_opt))
            .map_err(|e| format!("CreateRTV bloom: {e}"))?;
        let rtv = rtv_opt.ok_or("Missing bloom rtv")?;
        let mut srv_opt = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv_opt))
            .map_err(|e| format!("CreateSRV bloom: {e}"))?;
        let srv = srv_opt.ok_or("Missing bloom srv")?;
        Ok((tex, rtv, srv))
    }
}

fn create_lut_texture(
    device: &ID3D11Device,
    lut: &Lut3D,
) -> Result<(ID3D11Texture3D, ID3D11ShaderResourceView), String> {
    let n = lut.size as u32;
    let desc = D3D11_TEXTURE3D_DESC {
        Width: n,
        Height: n,
        Depth: n,
        MipLevels: 1,
        Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: lut.rgba32f.as_ptr() as *const c_void,
        SysMemPitch: n * 16,
        SysMemSlicePitch: n * n * 16,
    };
    unsafe {
        let mut tex_opt = None;
        device
            .CreateTexture3D(&desc, Some(&init), Some(&mut tex_opt))
            .map_err(|e| format!("CreateTexture3D LUT: {e}"))?;
        let tex = tex_opt.ok_or("Missing LUT tex")?;
        let mut srv_opt = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv_opt))
            .map_err(|e| format!("CreateSRV LUT: {e}"))?;
        let srv = srv_opt.ok_or("Missing LUT srv")?;
        Ok((tex, srv))
    }
}

fn compile_hlsl(source: &str, entry: &str, target: &str) -> Result<ID3DBlob, String> {
    let entry_c = format!("{entry}\0");
    let target_c = format!("{target}\0");
    let mut code: Option<ID3DBlob> = None;
    let mut errs: Option<ID3DBlob> = None;
    unsafe {
        let res = D3DCompile(
            source.as_ptr() as *const c_void,
            source.len(),
            PCSTR(b"yorulut.hlsl\0".as_ptr()),
            None,
            None,
            PCSTR(entry_c.as_ptr()),
            PCSTR(target_c.as_ptr()),
            1 << 15, // D3DCOMPILE_OPTIMIZATION_LEVEL3
            0,
            &mut code,
            Some(&mut errs),
        );
        if let Err(e) = res {
            let msg = errs
                .map(|b| {
                    std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())
                        .to_vec()
                })
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            return Err(format!("HLSL compile({entry}): {e} {msg}"));
        }
        code.ok_or_else(|| "Empty HLSL blob".to_string())
    }
}

fn compile_ps(device: &ID3D11Device, entry: &str) -> Result<ID3D11PixelShader, String> {
    let blob = compile_hlsl(HLSL_SOURCE, entry, "ps_5_0")?;
    unsafe {
        let mut ps_opt = None;
        device
            .CreatePixelShader(
                std::slice::from_raw_parts(
                    blob.GetBufferPointer() as *const u8,
                    blob.GetBufferSize(),
                ),
                None,
                Some(&mut ps_opt),
            )
            .map_err(|e| format!("CreatePixelShader({entry}): {e}"))?;
        ps_opt.ok_or_else(|| format!("Missing PS {entry}"))
    }
}

const HLSL_SOURCE: &str = r#"
Texture2D<float4> tex_desktop : register(t0);
Texture3D<float4> tex_lut     : register(t1);
Texture2D<float4> tex_bloom   : register(t2);
SamplerState      samp_lin    : register(s0);

cbuffer Params : register(b0) {
    float2 u_res;
    float2 u_bloom_dir;
    float  u_lut_size;
    float  u_lut_intensity;
    float  u_bloom;
    float  u_ca;
    float  u_scanlines;
    float  u_grain;
    float  u_vignette;
    float  u_contrast;
    float  u_vibrance;
    float  u_time;
    float  u_split_preview;
    float  u_split_pos;
    float  u_shadow_hue;
    float  u_shadow_amt;
    float  u_high_hue;
    float  u_high_amt;
    float  u_temperature;
    float  u_tint;
    float  u_hue_shift;
    float  u_black_lift;
    float  u_exposure;
    float  u_gamma;
    float  u_bloom_thresh;
    float  u_sharpness;
    float  u_dither;
    float  u_protect_center;
    float  u_hdr_scrgb;
    float  u_pad;
};

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(uint vid : SV_VertexID) {
    VSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float luma(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float3 decode_desktop(float3 c) {
    if (u_hdr_scrgb > 0.5) {
        return pow(saturate(max(c, 0.0)), 1.0 / 2.2);
    }
    return saturate(c);
}

float4 ps_bloom_extract(VSOut inp) : SV_TARGET {
    float2 px = u_bloom_dir * 2.0;
    float3 c0 = decode_desktop(tex_desktop.SampleLevel(samp_lin, inp.uv, 0).rgb);
    float3 c1 = decode_desktop(tex_desktop.SampleLevel(samp_lin, inp.uv + float2(-px.x, -px.y), 0).rgb);
    float3 c2 = decode_desktop(tex_desktop.SampleLevel(samp_lin, inp.uv + float2( px.x, -px.y), 0).rgb);
    float3 c3 = decode_desktop(tex_desktop.SampleLevel(samp_lin, inp.uv + float2(-px.x,  px.y), 0).rgb);
    float3 c4 = decode_desktop(tex_desktop.SampleLevel(samp_lin, inp.uv + float2( px.x,  px.y), 0).rgb);
    float3 avg = (c0 * 0.4 + (c1 + c2 + c3 + c4) * 0.15);

    // Grade bloom source through active Contrast + 3D LUT so highlights glow in LUT colors
    // instead of bleeding raw gray or un-graded wallpaper tint over the screen.
    float3 graded = saturate((avg - 0.5) * u_contrast + 0.5);
    if (u_lut_intensity > 0.001) {
        float lut_scale = (u_lut_size - 1.0) / u_lut_size;
        float lut_offset = 0.5 / u_lut_size;
        float3 lut_col = tex_lut.SampleLevel(samp_lin, graded * lut_scale + lut_offset, 0).rgb;
        graded = lerp(graded, lut_col, u_lut_intensity);
    }

    float max_c = max(graded.r, max(graded.g, graded.b));
    float min_c = min(graded.r, min(graded.g, graded.b));
    float chroma = saturate((max_c - min_c) * 1.5);
    float br = max(luma(graded), max_c * 0.88);
    float thresh = lerp(u_bloom_thresh, max(0.22, u_bloom_thresh - 0.08), chroma * 0.5);
    float mask = smoothstep(thresh, min(0.99, thresh + 0.28), br);
    return float4(graded * mask, 1.0);
}

float4 ps_bloom_blur(VSOut inp) : SV_TARGET {
    static const float weights[5] = { 0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216 };
    float3 acc = tex_desktop.SampleLevel(samp_lin, inp.uv, 0).rgb * weights[0];
    [unroll]
    for (int i = 1; i < 5; ++i) {
        float2 off = u_bloom_dir * (float)i * 1.4;
        acc += tex_desktop.SampleLevel(samp_lin, inp.uv + off, 0).rgb * weights[i];
        acc += tex_desktop.SampleLevel(samp_lin, inp.uv - off, 0).rgb * weights[i];
    }
    return float4(acc, 1.0);
}

float hash12(float2 p) {
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float3 hue_to_rgb(float h) {
    float x = frac(h) * 6.0;
    float3 rgb = float3(abs(x - 3.0) - 1.0, 2.0 - abs(x - 2.0), 2.0 - abs(x - 4.0));
    return saturate(rgb);
}

float3 rotate_hue(float3 col, float shift) {
    float angle = shift * 6.2831853;
    float cos_a = cos(angle);
    float sin_a = sin(angle);
    float3 u = float3(0.57735027, 0.57735027, 0.57735027);
    float dot_k = (col.r + col.g + col.b) / 3.0;
    float3 cr = cross(u, col);
    return saturate(col * cos_a + cr * sin_a + dot_k * (1.0 - cos_a));
}

float3 apply_vibrance(float3 col, float vib) {
    float avg = (col.r + col.g + col.b) / 3.0;
    float mx = max(col.r, max(col.g, col.b));
    float amt = (mx - avg) * (-vib * 3.0);
    return lerp(col, float3(mx, mx, mx), amt);
}

float4 ps_composite(VSOut inp) : SV_TARGET {
    float2 uv = inp.uv;
    float3 orig = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv, 0).rgb);

    if (u_split_preview > 0.5) {
        float line_dist = abs(uv.x - u_split_pos) * u_res.x;
        if (line_dist < 1.5) {
            return float4(0.40, 0.83, 1.0, 1.0);
        }
        if (uv.x < u_split_pos) {
            return float4(orig, 1.0);
        }
    }

    // Radial Chromatic Aberration (center-protected when u_protect_center > 0.5)
    float3 col = orig;
    if (u_ca > 0.002) {
        float2 centered = uv - 0.5;
        float dist = length(centered * float2(1.25, 1.0));
        float inner = u_protect_center > 0.5 ? 0.30 : 0.05;
        float edge = smoothstep(inner, 0.92, dist);
        float2 shift = normalize(centered + 1e-5) * (edge * u_ca * 0.0042);
        col.r = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv + shift, 0).rgb).r;
        col.b = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv - shift, 0).rgb).b;
    }

    // Contrast-adaptive sharpening (CAS-style unsharp clarity)
    if (u_sharpness > 0.002) {
        float2 texel = 1.0 / u_res;
        float3 n = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv + float2(0.0, -texel.y), 0).rgb);
        float3 s = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv + float2(0.0,  texel.y), 0).rgb);
        float3 w = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv + float2(-texel.x, 0.0), 0).rgb);
        float3 e = decode_desktop(tex_desktop.SampleLevel(samp_lin, uv + float2( texel.x, 0.0), 0).rgb);
        float3 blur_cross = (n + s + w + e) * 0.25;
        float3 high_freq = col - blur_cross;
        float edge_lim = 1.0 - saturate(length(high_freq) * 3.0);
        col = saturate(col + high_freq * u_sharpness * 1.35 * (0.35 + 0.65 * edge_lim));
    }

    // Exposure & Gamma
    if (abs(u_exposure) > 0.001) {
        col = saturate(col * pow(2.0, u_exposure * 1.4));
    }
    if (abs(u_gamma - 1.0) > 0.001) {
        col = pow(max(col, 0.0), 1.0 / clamp(u_gamma, 0.75, 1.35));
    }

    // Contrast & vibrance pre-LUT
    col = saturate((col - 0.5) * u_contrast + 0.5);
    if (abs(u_vibrance) > 0.001) {
        col = saturate(apply_vibrance(col, u_vibrance));
    }

    // 3D LUT trilinear sample with exact half-texel correction
    if (u_lut_intensity > 0.001) {
        float lut_scale = (u_lut_size - 1.0) / u_lut_size;
        float lut_offset = 0.5 / u_lut_size;
        float3 lut_col = tex_lut.SampleLevel(samp_lin, col * lut_scale + lut_offset, 0).rgb;
        col = lerp(col, lut_col, u_lut_intensity);
    }

    // Color Lab adjustments (match Rust bake_grade_to_lut)
    if (u_black_lift > 0.001) {
        col = col * (1.0 - u_black_lift) + u_black_lift;
    }
    if (abs(u_temperature) > 0.001) {
        col.r = saturate(col.r + u_temperature * 0.12);
        col.b = saturate(col.b - u_temperature * 0.12);
    }
    if (abs(u_tint) > 0.001) {
        col.r = saturate(col.r + u_tint * 0.06);
        col.g = saturate(col.g - u_tint * 0.10);
        col.b = saturate(col.b + u_tint * 0.06);
    }
    if (abs(u_hue_shift) > 0.001) {
        col = rotate_hue(col, u_hue_shift);
    }
    float y_lab = luma(col);
    if (u_shadow_amt > 0.001) {
        float3 st = hue_to_rgb(u_shadow_hue);
        float w_sh = pow(1.0 - saturate(y_lab / 0.52), 1.4) * saturate(y_lab * 5.0);
        float3 target = saturate(col * (0.45 + st * 0.95));
        col = lerp(col, target, w_sh * u_shadow_amt);
    }
    if (u_high_amt > 0.001) {
        float3 ht = hue_to_rgb(u_high_hue);
        float w_hi = pow(saturate((y_lab - 0.36) / 0.58), 1.3) * saturate((1.0 - y_lab) * 5.0);
        float3 target = saturate(col * (0.55 + ht * 0.75));
        col = lerp(col, target, w_hi * u_high_amt);
    }

    // Neon highlight bloom (soft screen-like blend)
    if (u_bloom > 0.002) {
        float3 b = tex_bloom.SampleLevel(samp_lin, uv, 0).rgb;
        col = saturate(col + b * u_bloom * 0.72 * (1.0 - col * 0.35));
    }

    // Subtle cyberpunk scanlines
    if (u_scanlines > 0.002) {
        float wave = sin(uv.y * u_res.y * 1.5707963);
        float scan = 1.0 - u_scanlines * 0.14 * (0.5 - 0.5 * wave);
        col *= scan;
    }

    // Organic micro film grain
    if (u_grain > 0.002) {
        float n = hash12(uv * u_res + float2(u_time * 37.0, u_time * 19.0)) - 0.5;
        col += n * u_grain * 0.075;
    }

    // Moody edge vignette
    if (u_vignette > 0.002) {
        float2 d = (uv - 0.5) * float2(1.12, 1.0);
        float vig = smoothstep(0.32, 0.96, length(d));
        col *= 1.0 - vig * u_vignette * 0.55;
    }

    // Triangular de-banding dither (prevents 8-bit banding on smooth twilight gradients)
    if (u_dither > 0.002) {
        float2 px_coord = uv * u_res;
        float n1 = hash12(px_coord);
        float n2 = hash12(px_coord + float2(13.7, 29.3));
        float tri = (n1 + n2 - 1.0) / 255.0;
        col += tri * u_dither * 1.2;
    }

    return float4(saturate(col), 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlsl_shaders_compile_cleanly() {
        compile_hlsl(HLSL_SOURCE, "vs_main", "vs_5_0").expect("vs_main");
        compile_hlsl(HLSL_SOURCE, "ps_bloom_extract", "ps_5_0").expect("ps_bloom_extract");
        compile_hlsl(HLSL_SOURCE, "ps_bloom_blur", "ps_5_0").expect("ps_bloom_blur");
        compile_hlsl(HLSL_SOURCE, "ps_composite", "ps_5_0").expect("ps_composite");
    }
}
