use crate::d2d::to_wide;
use std::mem::{size_of, zeroed};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetMonitorInfoW, MonitorFromPoint, SetBkColor,
    SetTextColor, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY,
    FF_DONTCARE, HBRUSH, HDC, HFONT, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, GetWindowTextW, IsDialogMessageW, PostMessageW, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, ES_AUTOHSCROLL, GWLP_USERDATA, HMENU,
    IDCANCEL, IDOK, MSG, SW_SHOWNORMAL, WDA_EXCLUDEFROMCAPTURE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_SETFONT, WNDCLASSW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::PCWSTR;

const EM_SETSEL: u32 = 0x00B1;
const ID_EDIT: usize = 201;

struct DialogState {
    edit_hwnd: HWND,
    bg_brush: HBRUSH,
    edit_brush: HBRUSH,
    done: bool,
    accepted: bool,
    result: String,
}

pub fn prompt_preset_name(
    owner: HWND,
    title: &str,
    label: &str,
    initial: &str,
    ok_label: &str,
    cancel_label: &str,
) -> Option<String> {
    unsafe {
        let scale = {
            let d = GetDpiForSystem();
            if d == 0 {
                1.0
            } else {
                (d as f32 / 96.0).clamp(1.0, 2.5)
            }
        };

        let w = (360.0 * scale).round() as i32;
        let h = (156.0 * scale).round() as i32;

        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        let (x, y) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            (
                mi.rcWork.left + ((mi.rcWork.right - mi.rcWork.left) - w) / 2,
                mi.rcWork.top + ((mi.rcWork.bottom - mi.rcWork.top) - h) / 2,
            )
        } else {
            (300, 300)
        };

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_w = to_wide("YoruLutNameDialog");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dlg_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..zeroed()
        };
        let _ = RegisterClassW(&wc);

        let title_w = to_wide(title);
        let dlg = CreateWindowExW(
            WS_EX_TOPMOST,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;

        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            dlg,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let _ = SetWindowDisplayAffinity(dlg, WDA_EXCLUDEFROMCAPTURE);

        let font_name = to_wide("Segoe UI");
        let font: HFONT = CreateFontW(
            (-14.0 * scale).round() as i32,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(font_name.as_ptr()),
        );

        let pad = (14.0 * scale).round() as i32;
        let static_cls = to_wide("STATIC");
        let lbl_w = to_wide(label);
        let lbl_hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(static_cls.as_ptr()),
            PCWSTR(lbl_w.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            pad,
            (12.0 * scale).round() as i32,
            w - pad * 2 - 16,
            (20.0 * scale).round() as i32,
            Some(dlg),
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;

        let edit_cls = to_wide("EDIT");
        let init_w = to_wide(initial);
        let edit_hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(edit_cls.as_ptr()),
            PCWSTR(init_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            pad,
            (38.0 * scale).round() as i32,
            w - pad * 2 - 16,
            (28.0 * scale).round() as i32,
            Some(dlg),
            Some(HMENU(ID_EDIT as *mut _)),
            Some(hinst.into()),
            None,
        )
        .ok()?;

        let btn_cls = to_wide("BUTTON");
        let ok_w = to_wide(ok_label);
        let cancel_w = to_wide(cancel_label);
        let btn_w = (96.0 * scale).round() as i32;
        let btn_h = (28.0 * scale).round() as i32;
        let btn_y = (78.0 * scale).round() as i32;

        let ok_hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(btn_cls.as_ptr()),
            PCWSTR(ok_w.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            w - pad - 16 - btn_w * 2 - (8.0 * scale).round() as i32,
            btn_y,
            btn_w,
            btn_h,
            Some(dlg),
            Some(HMENU(IDOK.0 as usize as *mut _)),
            Some(hinst.into()),
            None,
        )
        .ok()?;

        let cancel_hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(btn_cls.as_ptr()),
            PCWSTR(cancel_w.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            w - pad - 16 - btn_w,
            btn_y,
            btn_w,
            btn_h,
            Some(dlg),
            Some(HMENU(IDCANCEL.0 as usize as *mut _)),
            Some(hinst.into()),
            None,
        )
        .ok()?;

        for ctrl in [lbl_hwnd, edit_hwnd, ok_hwnd, cancel_hwnd] {
            let _ = SendMessageW(ctrl, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }

        let mut state = Box::new(DialogState {
            edit_hwnd,
            bg_brush: CreateSolidBrush(COLORREF(0x0022120E)),   // #0E1222
            edit_brush: CreateSolidBrush(COLORREF(0x003A2119)), // #19213A
            done: false,
            accepted: false,
            result: String::new(),
        });
        let state_ptr: *mut DialogState = &mut *state;
        SetWindowLongPtrW(dlg, GWLP_USERDATA, state_ptr as isize);

        let _ = ShowWindow(dlg, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(dlg);
        let _ = SetFocus(Some(edit_hwnd));
        let _ = SendMessageW(edit_hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));

        let mut msg: MSG = zeroed();
        while !state.done && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(dlg, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = DestroyWindow(dlg);
        let _ = DeleteObject(HGDIOBJ(state.bg_brush.0));
        let _ = DeleteObject(HGDIOBJ(state.edit_brush.0));
        let _ = DeleteObject(HGDIOBJ(font.0));

        if state.accepted {
            let trimmed = state.result.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        None
    }
}

unsafe extern "system" fn dlg_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut DialogState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut _);
            unsafe {
                SetTextColor(hdc, COLORREF(0x00FFF4EE));
                SetBkColor(hdc, COLORREF(0x0022120E));
            }
            LRESULT(st.bg_brush.0 as isize)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            unsafe {
                SetTextColor(hdc, COLORREF(0x00FFF4EE));
                SetBkColor(hdc, COLORREF(0x003A2119));
            }
            LRESULT(st.edit_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            if id == IDOK.0 {
                let mut buf = [0u16; 128];
                let len = unsafe { GetWindowTextW(st.edit_hwnd, &mut buf) } as usize;
                st.result = String::from_utf16_lossy(&buf[..len]);
                st.accepted = true;
                st.done = true;
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            } else if id == IDCANCEL.0 {
                st.accepted = false;
                st.done = true;
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            st.done = true;
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
