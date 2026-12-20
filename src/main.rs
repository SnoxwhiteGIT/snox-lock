// Snox-Lock: Vollbild-Schwarz mit Countdown auf allen Monitoren, bis der
// Timer ablaeuft. Keine echte Kernel-Sperre -- nur eine topmost Overlay-Reihe,
// die Esc, Alt+Tab, Alt+F4 und Windows-Taste wegfangt. Ctrl+Alt+Del ist eine
// Secure Attention Sequence und bleibt bewusst offen (nicht user-mode blockbar).

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]
// WINDOWS laeuft nur im UI-Thread -- deshalb ist static mut akzeptabel.
#![allow(static_mut_refs)]

use std::env;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    EnumDisplayMonitors, FillRect, GetMonitorInfoW, InvalidateRect, SelectObject,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_BOLD, HBRUSH,
    HDC, HFONT, HGDIOBJ, HMONITOR, MONITORINFO, OUT_TT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F4, VK_LWIN, VK_RWIN, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    LoadCursorW, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowsHookExW,
    ShowCursor, ShowWindow, TranslateMessage, UnhookWindowsHookEx, HCURSOR, HHOOK,
    HICON, IDC_ARROW, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, MONITORINFOF_PRIMARY, MSG,
    SW_SHOW, WH_KEYBOARD_LL, WM_DESTROY, WM_KEYDOWN, WM_PAINT, WM_SYSKEYDOWN,
    WM_TIMER, WNDCLASSEXW, WNDCLASS_STYLES, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    HC_ACTION,
};

const TIMER_ID: usize = 1;
const CLASS_NAME: PCWSTR = w!("SnoxLockOverlay");

static REMAINING_SECS: AtomicI32 = AtomicI32::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

// Alle erzeugten Overlay-Fenster. Zugriff nur aus dem UI-Thread -- deshalb
// reicht static mut; wir haben keinen zweiten Thread, der mitliest.
static mut WINDOWS: Vec<isize> = Vec::new();

fn dbg(msg: &str) {
    let wide: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    // OutputDebugStringW ist UI-sicher und ohne nutzbaren Fehlerpfad.
    unsafe { OutputDebugStringW(PCWSTR(wide.as_ptr())) };
}

fn parse_minutes() -> u32 {
    // Akzeptiert "--minutes N" und "-m N". Default 5, damit ein fehlender
    // Arg nicht abstuerzt -- fire-and-forget vom USB-Drop aus.
    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if (a == "--minutes" || a == "-m") && i + 1 < args.len() {
            if let Ok(n) = args[i + 1].parse::<u32>() {
                if n > 0 {
                    return n.min(24 * 60);
                }
            }
        }
        i += 1;
    }
    5
}

fn format_time(secs: i32) -> String {
    let s = secs.max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            let remaining = REMAINING_SECS.fetch_sub(1, Ordering::Relaxed) - 1;
            if remaining <= 0 {
                PostQuitMessage(0);
            } else {
                // Alle Overlays neu zeichnen -- der Sekunden-Takt sitzt nur auf
                // dem Primary-Fenster, der Rest wird von hier aus invalidiert.
                for &raw in WINDOWS.iter() {
                    let w = HWND(raw as *mut c_void);
                    let _ = InvalidateRect(Some(w), None, true);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint(hwnd, hdc, &ps.rcPaint);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint(hwnd: HWND, hdc: HDC, rc: &RECT) {
    // Schwarzer Hintergrund -- einfacher Solid Brush, wird am Ende freigegeben.
    let brush: HBRUSH = CreateSolidBrush(COLORREF(0));
    FillRect(hdc, rc, brush);
    let _ = DeleteObject(HGDIOBJ(brush.0));

    let height = rc.bottom - rc.top;
    // Zeit zentriert, Schrift skaliert mit Bildschirmhoehe.
    let time_size = (height / 5).max(48);
    let label_size = (height / 20).max(20);

    let time_font = create_font(time_size);
    let label_font = create_font(label_size);

    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, COLORREF(0x00FFFFFF));

    let text = format_time(REMAINING_SECS.load(Ordering::Relaxed));
    let mut wide: Vec<u16> = text.encode_utf16().collect();

    // Label ("Bildschirmzeit gesperrt") nur auf dem Primary, erkennbar an der
    // ersten HWND in WINDOWS.
    let is_primary = hwnd_is_primary(hwnd);

    let mut time_rect = *rc;
    if is_primary {
        time_rect.bottom = rc.top + (height * 55) / 100;
    }

    let prev = SelectObject(hdc, HGDIOBJ(time_font.0));
    DrawTextW(
        hdc,
        &mut wide,
        &mut time_rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    SelectObject(hdc, prev);

    if is_primary {
        let mut label_rect = *rc;
        label_rect.top = rc.top + (height * 60) / 100;
        label_rect.bottom = rc.top + (height * 75) / 100;
        let mut label: Vec<u16> = "Bildschirmzeit gesperrt".encode_utf16().collect();
        let prev2 = SelectObject(hdc, HGDIOBJ(label_font.0));
        DrawTextW(
            hdc,
            &mut label,
            &mut label_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(hdc, prev2);
    }

    let _ = DeleteObject(HGDIOBJ(time_font.0));
    let _ = DeleteObject(HGDIOBJ(label_font.0));
}

unsafe fn create_font(size: i32) -> HFONT {
    CreateFontW(
        size,
        0,
        0,
        0,
        FW_BOLD.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_TT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 as u32) | (FF_DONTCARE.0 as u32),
        w!("Segoe UI"),
    )
}

unsafe fn hwnd_is_primary(hwnd: HWND) -> bool {
    WINDOWS.first().copied() == Some(hwnd.0 as isize)
}

struct MonitorCtx {
    hinstance: HINSTANCE,
}

unsafe extern "system" fn monitor_enum_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let ctx = &*(lparam.0 as *const MonitorCtx);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        dbg("snox-lock: GetMonitorInfoW fehlgeschlagen\n");
        return TRUE;
    }
    let r = mi.rcMonitor;
    let is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;

    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        CLASS_NAME,
        w!("snox-lock"),
        WS_POPUP,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        None,
        None,
        Some(ctx.hinstance),
        None,
    );

    match hwnd {
        Ok(h) => {
            if is_primary {
                WINDOWS.insert(0, h.0 as isize);
                let _ = SetTimer(Some(h), TIMER_ID, 1000, None);
            } else {
                WINDOWS.push(h.0 as isize);
            }
            let _ = ShowWindow(h, SW_SHOW);
        }
        Err(_) => dbg("snox-lock: CreateWindowExW fehlgeschlagen\n"),
    }
    TRUE
}

// Low-Level-Keyboard-Hook: frisst Esc, Alt+Tab, Alt+F4 und beide Windows-Tasten.
// Ctrl+Alt+Del geht als SAS immer durch -- user-mode kann das nicht blockieren.
unsafe extern "system" fn ll_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode as u16;
        let alt_down = (info.flags.0 & LLKHF_ALTDOWN.0) != 0;
        let is_down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
        if is_down {
            let block = vk == VK_ESCAPE.0
                || vk == VK_LWIN.0
                || vk == VK_RWIN.0
                || (alt_down && vk == VK_TAB.0)
                || (alt_down && vk == VK_F4.0);
            if block {
                return LRESULT(1);
            }
        }
    }
    let hook = HHOOK(HOOK_HANDLE.load(Ordering::Relaxed) as *mut c_void);
    CallNextHookEx(Some(hook), code, wparam, lparam)
}

fn main() {
    let minutes = parse_minutes();
    REMAINING_SECS.store((minutes as i32) * 60, Ordering::Relaxed);

    unsafe {
        let hmodule = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(_) => {
                dbg("snox-lock: GetModuleHandleW failed\n");
                return;
            }
        };
        // HMODULE und HINSTANCE sind beide *mut c_void -- Win32 unterscheidet
        // historisch, laufzeittechnisch identisch.
        let hinstance = HINSTANCE(hmodule.0);

        let cursor: HCURSOR = LoadCursorW(None, IDC_ARROW).unwrap_or(HCURSOR(std::ptr::null_mut()));

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON(std::ptr::null_mut()),
            hCursor: cursor,
            hbrBackground: HBRUSH(std::ptr::null_mut()),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: CLASS_NAME,
            hIconSm: HICON(std::ptr::null_mut()),
        };

        if RegisterClassExW(&wc) == 0 {
            dbg("snox-lock: RegisterClassExW failed\n");
            return;
        }

        let ctx = MonitorCtx { hinstance };
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM(&ctx as *const _ as isize),
        );

        if WINDOWS.is_empty() {
            dbg("snox-lock: kein Monitor gefunden\n");
            return;
        }

        // Cursor verstecken. ShowCursor fuehrt intern einen Zaehler; am Ende
        // drehen wir ihn wieder hoch, damit der Eltern-Desktop den Cursor hat.
        let _ = ShowCursor(false);

        // Keyboard-Hook. Falls das scheitert laufen wir trotzdem weiter --
        // die Overlays decken den Bildschirm so oder so ab.
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), Some(hinstance), 0) {
            Ok(h) => HOOK_HANDLE.store(h.0 as isize, Ordering::Relaxed),
            Err(_) => dbg("snox-lock: SetWindowsHookExW failed\n"),
        }

        // Message-Loop.
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Aufraeumen.
        let hook_raw = HOOK_HANDLE.swap(0, Ordering::Relaxed);
        if hook_raw != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(hook_raw as *mut c_void));
        }
        let _ = ShowCursor(true);
    }
}
